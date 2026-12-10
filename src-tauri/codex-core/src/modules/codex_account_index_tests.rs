use super::*;
use std::sync::{Barrier, MutexGuard};

struct Store {
    root: PathBuf,
    previous: Option<std::ffi::OsString>,
    previous_codex_home: Option<std::ffi::OsString>,
    _environment: MutexGuard<'static, ()>,
}

impl Store {
    fn new() -> Self {
        let environment = crate::modules::test_support::env_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let root =
            std::env::temp_dir().join(format!("desko-index-concurrency-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let previous = std::env::var_os("COCKPIT_TOOLS_TEST_DATA_DIR");
        let previous_codex_home = std::env::var_os("CODEX_HOME");
        std::env::set_var("COCKPIT_TOOLS_TEST_DATA_DIR", &root);
        std::env::set_var("CODEX_HOME", root.join("official"));
        Self {
            root,
            previous,
            previous_codex_home,
            _environment: environment,
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
        match &self.previous {
            Some(value) => std::env::set_var("COCKPIT_TOOLS_TEST_DATA_DIR", value),
            None => std::env::remove_var("COCKPIT_TOOLS_TEST_DATA_DIR"),
        }
        match &self.previous_codex_home {
            Some(value) => std::env::set_var("CODEX_HOME", value),
            None => std::env::remove_var("CODEX_HOME"),
        }
    }
}

fn api(id: usize) -> CodexAccount {
    upsert_api_key_account(
        format!("sk-synthetic-index-test-{id}"),
        None,
        None,
        None,
        None,
        vec![],
        None,
        None,
        false,
        false,
        HashMap::new(),
        None,
        None,
        None,
    )
    .unwrap()
}

fn oauth(email: &str, workspace: &str) -> CodexAccount {
    let claims = serde_json::json!({
        "email": email,
        "https://api.openai.com/auth": {
            "chatgpt_account_id": workspace,
            "chatgpt_user_id": "synthetic-user",
        },
    });
    let token = format!("e30.{}.synthetic", URL_SAFE_NO_PAD.encode(claims.to_string()));
    upsert_account(CodexTokens {
        id_token: token.clone(),
        access_token: token,
        refresh_token: Some("synthetic-stored-refresh".into()),
    }).unwrap()
}

fn write_local_oauth(account: &CodexAccount) {
    let home = get_codex_home();
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("auth.json"), serde_json::json!({
        "auth_mode": "chatgpt",
        "tokens": {
            "id_token": account.tokens.id_token,
            "access_token": account.tokens.access_token,
            "refresh_token": "synthetic-local-refresh",
            "account_id": account.account_id,
        },
    }).to_string()).unwrap();
}

#[test]
fn quota_authority_recovers_from_a_stale_running_profile() {
    let store = Store::new();
    let mut account = oauth("refresh@example.invalid", "workspace-a");
    let stale_home = store.root.join("running-profile");
    fs::create_dir_all(&stale_home).unwrap();
    fs::write(stale_home.join("auth.json"), build_auth_file_value(&account).unwrap().to_string()).unwrap();

    mark_account_requires_reauth(&mut account, "refresh_token_expired").unwrap();
    let mut claims = decode_jwt_payload_value(&account.tokens.access_token).unwrap();
    claims["exp"] = serde_json::json!(now_timestamp() + 3600);
    let fresh_access = format!("e30.{}.synthetic", URL_SAFE_NO_PAD.encode(claims.to_string()));
    let mut auth = build_auth_file_value(&account).unwrap();
    auth["tokens"]["access_token"] = serde_json::json!(fresh_access);
    auth["tokens"]["refresh_token"] = serde_json::json!("synthetic-new-refresh");
    fs::create_dir_all(get_codex_home()).unwrap();
    fs::write(get_auth_json_path(), auth.to_string()).unwrap();

    let runtime = CodexQuotaRuntimeSnapshot {
        process_entries: Arc::new(vec![(42, Some(stale_home.to_string_lossy().into_owned()))]),
        wsl_homes: Arc::new(Vec::new()),
        running_oauth_account_ids: Ok(Arc::new(HashSet::from([account.id.clone()]))),
    };
    assert!(sync_account_from_preferred_authority_sources(&mut account, &runtime).unwrap());
    assert_eq!(account.tokens.access_token, fresh_access);
    assert_eq!(account.tokens.refresh_token.as_deref(), Some("synthetic-new-refresh"));
    assert!(!load_account(&account.id).unwrap().requires_reauth);
}

#[test]
fn wsl_runtime_owns_only_the_matching_oauth_account() {
    let store = Store::new();
    let account = oauth("wsl@example.invalid", "workspace-a");
    let other = oauth("wsl@example.invalid", "workspace-b");
    let wsl_home = store.root.join("wsl-codex-home");
    fs::create_dir_all(&wsl_home).unwrap();
    fs::write(wsl_home.join("auth.json"), build_auth_file_value(&account).unwrap().to_string()).unwrap();
    let wsl = [(wsl_home, Some(account_wsl_identity(&account)))];

    let owners = running_codex_oauth_account_ids_from_entries(&[], &wsl);
    assert!(owners.contains(&account.id));
    assert!(!owners.contains(&other.id));
    let snapshot = CodexQuotaRuntimeSnapshot {
        process_entries: Arc::new(Vec::new()),
        wsl_homes: Arc::new(wsl.iter().map(|(path, _)| path.clone()).collect()),
        running_oauth_account_ids: Ok(Arc::new(owners)),
    };
    assert!(ensure_quota_refresh_ownership(&snapshot, &account.id).is_err());
    assert!(ensure_quota_refresh_ownership(&snapshot, &other.id).is_ok());
}

#[test]
fn current_account_recovers_local_login_without_a_previous_switch() {
    let store = Store::new();
    let account = oauth("current@example.invalid", "workspace-a");
    write_local_oauth(&account);
    let index_path = store.root.join("codex_accounts.json");
    let index_before = fs::read(&index_path).unwrap();
    let auth_before = fs::read(get_auth_json_path()).unwrap();
    assert!(load_account_index().current_account_id.is_none());

    let current = get_current_account().expect("recognize the official local login");
    assert_eq!(current.id, account.id);
    assert_eq!(current.tokens.refresh_token, account.tokens.refresh_token);
    assert_eq!(fs::read(&index_path).unwrap(), index_before, "ordinary reads stay read-only");

    list_accounts_checked().unwrap();
    assert_eq!(load_account_index().current_account_id.as_deref(), Some(account.id.as_str()));
    assert_eq!(fs::read(get_auth_json_path()).unwrap(), auth_before);
    assert_eq!(load_account(&account.id).unwrap().tokens.refresh_token, account.tokens.refresh_token);
}

#[test]
fn current_account_recognition_distinguishes_workspaces_with_the_same_email() {
    let _store = Store::new();
    let _other = oauth("same@example.invalid", "workspace-a");
    let current = oauth("same@example.invalid", "workspace-b");
    write_local_oauth(&current);
    assert_eq!(get_current_account().unwrap().id, current.id);
    list_accounts_checked().unwrap();
    assert_eq!(load_account_index().current_account_id.as_deref(), Some(current.id.as_str()));
}

#[test]
fn current_account_recognition_does_not_pick_an_unmatched_saved_account() {
    let _store = Store::new();
    let mut local = oauth("same@example.invalid", "workspace-a");
    assert!(get_current_account().is_none(), "a saved account alone is not a login");
    local.account_id = Some("workspace-not-saved".into());
    write_local_oauth(&local);
    assert!(get_current_account().is_none());
    list_accounts_checked().unwrap();
    assert!(load_account_index().current_account_id.is_none());
}

#[test]
fn current_account_recognition_preserves_an_explicit_switch() {
    let _store = Store::new();
    let selected = oauth("selected@example.invalid", "workspace-a");
    let local = oauth("local@example.invalid", "workspace-b");
    record_current_account(&selected.id).unwrap();
    write_local_oauth(&local);
    assert_eq!(get_current_account().unwrap().id, selected.id);
    list_accounts_checked().unwrap();
    assert_eq!(load_account_index().current_account_id.as_deref(), Some(selected.id.as_str()));
}

#[test]
fn current_account_recognition_respects_the_configured_auth_store() {
    let _store = Store::new();
    let account = oauth("current@example.invalid", "workspace-a");
    write_local_oauth(&account);
    fs::write(get_config_toml_path(&get_codex_home()), "cli_auth_credentials_store = 'ephemeral'\n").unwrap();
    assert!(get_current_account().is_none());
    list_accounts_checked().unwrap();
    assert!(load_account_index().current_account_id.is_none());
}

#[test]
fn concurrent_upserts_keep_every_account_in_the_index() {
    let _store = Store::new();
    let barrier = Arc::new(Barrier::new(20));
    let threads: Vec<_> = (0..20)
        .map(|id| {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                api(id).id
            })
        })
        .collect();
    let expected: HashSet<_> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect();
    let index = load_account_index();
    assert_eq!(
        index
            .accounts
            .iter()
            .map(|a| a.id.clone())
            .collect::<HashSet<_>>(),
        expected
    );
    assert_eq!(list_accounts_checked().unwrap().len(), 20);
}

#[test]
fn concurrent_delete_plan_current_and_pending_creation_do_not_lose_or_resurrect_ids() {
    let _store = Store::new();
    let keep = api(1).id;
    let remove = api(2).id;
    let barrier = Arc::new(Barrier::new(4));
    std::thread::scope(|scope| {
        let start = barrier.clone();
        let kept_id = keep.clone();
        scope.spawn(move || {
            start.wait();
            for _ in 0..12 {
                update_account_plan_type_in_index(&kept_id, &Some("plus".into()), &None).unwrap();
            }
        });
        let start = barrier.clone();
        let kept_id = keep.clone();
        scope.spawn(move || {
            start.wait();
            for _ in 0..12 {
                record_current_account(&kept_id).unwrap();
            }
        });
        let start = barrier.clone();
        let removed_id = remove.clone();
        scope.spawn(move || {
            start.wait();
            remove_account(&removed_id).unwrap();
        });
        let start = barrier.clone();
        scope.spawn(move || {
            start.wait();
            for id in 0..12 {
                create_pending_oauth_account(
                    format!("pending-{id}@example.invalid"),
                    Default::default(),
                )
                .unwrap();
            }
        });
    });
    let index = load_account_index();
    assert_eq!(index.accounts.len(), 13);
    assert!(index.accounts.iter().all(|a| a.id != remove));
    assert_eq!(index.current_account_id.as_deref(), Some(keep.as_str()));
    assert_eq!(index.accounts.iter().find(|a| a.id == keep).unwrap().plan_type.as_deref(), Some("plus"));
    assert_eq!(list_accounts_checked().unwrap().len(), 13);
}

#[test]
fn unchecked_reads_never_rewrite_summaries_or_repair_a_missing_index() {
    let store = Store::new();
    let mut account = api(1);
    let path = store.root.join("codex_accounts.json");
    let original = fs::read(&path).unwrap();
    account.last_used += 100;
    save_account(&account).unwrap();
    assert_eq!(list_accounts()[0].last_used, account.last_used);
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::remove_file(&path).unwrap();
    assert!(load_account_index().accounts.is_empty());
    assert!(list_accounts().is_empty());
    assert!(!path.exists());
    assert_eq!(list_accounts_checked().unwrap().len(), 1);
    assert!(path.exists());
}

#[test]
fn account_backup_merge_and_import_keep_both_new_accounts() {
    let store = Store::new();
    let seed = api(1);
    let mut snapshot: serde_json::Value = serde_json::from_slice(
        &crate::modules::codex_account_backup::export_account_backup_at(&store.root).unwrap(),
    )
    .unwrap();
    snapshot["accounts"][0]["id"] = serde_json::Value::from("restored-account");
    let bytes = serde_json::to_vec(&snapshot).unwrap();
    let barrier = Arc::new(Barrier::new(2));
    std::thread::scope(|scope| {
        let start = barrier.clone();
        let root = &store.root;
        scope.spawn(move || {
            start.wait();
            assert_eq!(
                crate::modules::codex_account_backup::restore_account_backup_at(root, &bytes)
                    .unwrap(),
                1
            );
        });
        scope.spawn(move || {
            barrier.wait();
            api(2);
        });
    });
    let index = load_account_index();
    assert_eq!(index.accounts.len(), 3);
    assert!(index.accounts.iter().any(|a| a.id == seed.id));
    assert!(index.accounts.iter().any(|a| a.id == "restored-account"));
}
