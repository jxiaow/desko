//! Checkpoints for interrupted desktop edits and isolated web sessions.
use crate::{
    crypto::{self, EncryptedData},
    db::{Database, UpdateNoteInput},
    error::AppError,
    AppState,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const META_KEY: &str = "note_draft_checkpoints";
pub const COMPOSER_ID: &str = "@composer";

#[derive(Clone, Serialize, Deserialize)]
pub struct NoteDraft {
    pub id: String,
    pub input: UpdateNoteInput,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_revision: Option<i64>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Checkpoint {
    note_key: bool,
    sealed: EncryptedData,
    #[serde(default)]
    base_revision: Option<i64>,
    #[serde(default)]
    attachments: Option<Vec<String>>,
}

type Checkpoints = HashMap<String, Checkpoint>;

#[derive(Default)]
pub struct DraftCache(Option<Checkpoints>);

fn decode<T: serde::de::DeserializeOwned>(json: &str) -> Result<T, AppError> {
    serde_json::from_str(json).map_err(|error| AppError::Crypto(error.to_string()))
}

fn encode<T: Serialize>(value: &T) -> Result<String, AppError> {
    serde_json::to_string(value).map_err(|error| AppError::Crypto(error.to_string()))
}

fn read_checkpoints(db: &Database) -> Result<Checkpoints, AppError> {
    db.get_meta(META_KEY)?
        .as_deref()
        .map(decode)
        .transpose()
        .map(Option::unwrap_or_default)
}

fn rekey(mut checkpoints: Checkpoints, old: &[u8], new: &[u8]) -> Result<Checkpoints, AppError> {
    for checkpoint in checkpoints.values_mut().filter(|entry| !entry.note_key) {
        checkpoint.sealed =
            crypto::encrypt_password(&crypto::decrypt_password(&checkpoint.sealed, old)?, new)?;
    }
    Ok(checkpoints)
}

pub fn attachment_claims(db: &Database) -> Result<Option<Vec<String>>, AppError> {
    Ok(read_checkpoints(db)?
        .into_values()
        .map(|checkpoint| checkpoint.attachments)
        .collect::<Option<Vec<_>>>()
        .map(|groups| groups.into_iter().flatten().collect()))
}

pub fn rewrap_note(
    db: &Database,
    id: &str,
    old_key: &[u8],
    new_key: &[u8],
    protected: bool,
    old_revision: i64,
    new_revision: Option<i64>,
) -> Result<(), AppError> {
    let mut checkpoints = read_checkpoints(db)?;
    let Some(entry) = checkpoints.get_mut(id) else {
        return Ok(());
    };
    if entry.note_key == protected {
        return Ok(());
    }
    let plaintext = crypto::decrypt_password(&entry.sealed, old_key)?;
    entry.sealed = crypto::encrypt_password(&plaintext, new_key)?;
    entry.note_key = protected;
    if entry.base_revision == Some(old_revision) {
        entry.base_revision = new_revision.or(entry.base_revision);
    }
    if entry.attachments.is_none() {
        let input: UpdateNoteInput = decode(&plaintext)?;
        entry.attachments = Some(super::attachment_service::referenced_names(
            &input.content_html,
        ));
    }
    db.set_meta(META_KEY, &encode(&checkpoints)?)
}

pub fn rekey_disk(db: &Database, old: &[u8], new: &[u8]) -> Result<Option<String>, AppError> {
    db.get_meta(META_KEY)?
        .map(|json| encode(&rekey(decode(&json)?, old, new)?))
        .transpose()
}

impl DraftCache {
    pub fn session_only() -> Self {
        Self(Some(HashMap::new()))
    }

    fn read(&self, db: &Database) -> Result<Checkpoints, AppError> {
        match &self.0 {
            None => read_checkpoints(db),
            Some(checkpoints) => Ok(checkpoints.clone()),
        }
    }

    fn write(&mut self, db: &Database, checkpoints: Checkpoints) -> Result<(), AppError> {
        match &mut self.0 {
            None => db.set_meta(META_KEY, &encode(&checkpoints)?),
            Some(current) => {
                *current = checkpoints;
                Ok(())
            }
        }
    }

    fn stage(
        &mut self,
        db: &Database,
        key: &[u8],
        open_notes: &HashMap<String, Vec<u8>>,
        drafts: Vec<NoteDraft>,
    ) -> Result<(), AppError> {
        let mut checkpoints = self.read(db)?;
        for draft in drafts {
            let mut base_revision = None;
            let note_key = if draft.id == COMPOSER_ID {
                if draft.input.content_html.is_empty() {
                    checkpoints.remove(&draft.id);
                    continue;
                }
                None
            } else {
                let Some(note) = db.get_note(&draft.id)? else {
                    continue;
                };
                base_revision = draft.base_revision.or(Some(note.updated_at));
                if note.encrypted {
                    Some(
                        open_notes
                            .get(&draft.id)
                            .ok_or_else(|| AppError::Database("小记未解锁".into()))?
                            .as_slice(),
                    )
                } else {
                    None
                }
            };
            let sealed = crypto::encrypt_password(&encode(&draft.input)?, note_key.unwrap_or(key))?;
            checkpoints.insert(
                draft.id,
                Checkpoint {
                    note_key: note_key.is_some(),
                    sealed,
                    base_revision,
                    attachments: Some(super::attachment_service::referenced_names(
                        &draft.input.content_html,
                    )),
                },
            );
        }
        self.write(db, checkpoints)
    }

    fn recover(
        &self,
        db: &Database,
        key: &[u8],
        open_notes: &HashMap<String, Vec<u8>>,
    ) -> Result<Vec<NoteDraft>, AppError> {
        let mut out = Vec::new();
        for (id, checkpoint) in self.read(db)? {
            let note = if id == COMPOSER_ID {
                None
            } else {
                let Some(note) = db.get_note(&id)? else {
                    continue;
                };
                Some(note)
            };
            if let Some(note) = &note {
                if checkpoint.base_revision != Some(note.updated_at)
                    || checkpoint.note_key != note.encrypted
                {
                    continue;
                }
            }
            let key = if checkpoint.note_key {
                let Some(dek) = open_notes.get(&id) else {
                    continue;
                };
                dek
            } else {
                key
            };
            let Ok(input) =
                crypto::decrypt_password(&checkpoint.sealed, key).and_then(|json| decode(&json))
            else {
                continue;
            };
            out.push(NoteDraft {
                id,
                input,
                base_revision: checkpoint.base_revision,
            });
        }
        Ok(out)
    }

    pub fn saved(
        &mut self,
        db: &Database,
        id: &str,
        input: &UpdateNoteInput,
        key: &[u8],
        note_key: Option<&[u8]>,
    ) -> Result<(), AppError> {
        let mut checkpoints = self.read(db)?;
        let Some(checkpoint) = checkpoints.get(id) else {
            return Ok(());
        };
        let key = if checkpoint.note_key {
            note_key.ok_or(AppError::NotUnlocked)?
        } else {
            key
        };
        let Ok(pending) = crypto::decrypt_password(&checkpoint.sealed, key)
            .and_then(|json| decode::<UpdateNoteInput>(&json))
        else {
            return Ok(());
        };
        if pending == *input {
            checkpoints.remove(id);
            self.write(db, checkpoints)?;
        }
        Ok(())
    }

    pub fn remove(&mut self, db: &Database, ids: &[String]) -> Result<(), AppError> {
        let mut checkpoints = self.read(db)?;
        let mut changed = false;
        for id in ids {
            changed |= checkpoints.remove(id).is_some();
        }
        if changed {
            self.write(db, checkpoints)?;
        }
        Ok(())
    }

    pub fn clear(&mut self, db: &Database) -> Result<(), AppError> {
        self.write(db, HashMap::new())
    }

    pub fn rekeyed(&self, old: &[u8], new: &[u8]) -> Result<Self, AppError> {
        self.0
            .clone()
            .map(|checkpoints| rekey(checkpoints, old, new))
            .transpose()
            .map(Self)
    }
}

pub fn stage(state: &AppState, drafts: Vec<NoteDraft>) -> Result<(), AppError> {
    let master = state.master_key.lock().map_err(|_| AppError::NotUnlocked)?;
    let key = master.as_ref().ok_or(AppError::NotUnlocked)?;
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?;
    let open_notes = state
        .note_keys
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?;
    state
        .note_drafts
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?
        .stage(&db, key, &open_notes, drafts)
}

pub fn recover(state: &AppState) -> Result<Vec<NoteDraft>, AppError> {
    let master = state.master_key.lock().map_err(|_| AppError::NotUnlocked)?;
    let key = master.as_ref().ok_or(AppError::NotUnlocked)?;
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?;
    let open_notes = state
        .note_keys
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?;
    state
        .note_drafts
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?
        .recover(&db, key, &open_notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_checkpoints_survive_reopening_the_database() {
        let (db, path) = crate::db::setup_test_db();
        let key = [7; 32];
        let note = crate::services::note_service::create_note(
            &db,
            crate::db::CreateNoteInput {
                title: "note".into(),
                content_html: "old".into(),
                category: None,
            },
        )
        .unwrap();
        let checkpoint = |id: String, html: &str| NoteDraft {
            base_revision: None,
            id,
            input: UpdateNoteInput {
                title: String::new(),
                content_html: html.into(),
                category: None,
            },
        };
        DraftCache::default()
            .stage(
                &db,
                &key,
                &HashMap::new(),
                vec![
                    checkpoint(note.id.clone(), "last unsaved edit"),
                    checkpoint(COMPOSER_ID.into(), "unpublished text"),
                ],
            )
            .unwrap();
        let ciphertext = db.get_meta(META_KEY).unwrap().unwrap();
        assert!(
            !ciphertext.contains("unpublished text") && !ciphertext.contains("last unsaved edit")
        );
        assert!(DraftCache::session_only()
            .recover(&db, &key, &HashMap::new())
            .unwrap()
            .is_empty());
        drop(db);

        let db = Database::new(&path).unwrap();
        let mut cache = DraftCache::default();
        let recovered = cache.recover(&db, &key, &HashMap::new()).unwrap();
        assert!(recovered
            .iter()
            .any(|row| row.id == note.id && row.input.content_html == "last unsaved edit"));
        assert!(recovered
            .iter()
            .any(|row| row.id == COMPOSER_ID && row.input.content_html == "unpublished text"));
        crate::services::note_service::update_note(
            &db,
            &note.id,
            checkpoint(note.id.clone(), "newer saved edit").input,
        )
        .unwrap();
        assert!(cache
            .recover(&db, &key, &HashMap::new())
            .unwrap()
            .iter()
            .all(|row| row.id != note.id));
        cache
            .stage(
                &db,
                &key,
                &HashMap::new(),
                vec![checkpoint(COMPOSER_ID.into(), "")],
            )
            .unwrap();
        assert!(cache
            .recover(&db, &key, &HashMap::new())
            .unwrap()
            .is_empty());
        drop(db);
        crate::db::cleanup(&path);
    }

    #[test]
    fn an_unreadable_checkpoint_does_not_hide_a_valid_composer_or_its_attachment() {
        let db = Database::new(":memory:").unwrap();
        let key = [7; 32];
        let mut cache = DraftCache::default();
        let note = crate::services::note_service::create_note(
            &db,
            crate::db::CreateNoteInput {
                title: "note".into(),
                content_html: "saved".into(),
                category: None,
            },
        )
        .unwrap();
        let input = |html: &str| UpdateNoteInput {
            title: String::new(),
            content_html: html.into(),
            category: None,
        };
        cache
            .stage(
                &db,
                &key,
                &HashMap::new(),
                vec![
                    NoteDraft {
                        id: note.id.clone(),
                        input: input("draft"),
                        base_revision: None,
                    },
                    NoteDraft {
                        id: COMPOSER_ID.into(),
                        input: input("<img src=\"attachments/draft.png\">"),
                        base_revision: None,
                    },
                ],
            )
            .unwrap();
        let mut entries = read_checkpoints(&db).unwrap();
        entries.get_mut(&note.id).unwrap().sealed =
            crypto::encrypt_password("draft", &[9; 32]).unwrap();
        cache.write(&db, entries).unwrap();
        assert_eq!(
            cache.recover(&db, &key, &HashMap::new()).unwrap()[0].id,
            COMPOSER_ID
        );
        assert_eq!(attachment_claims(&db).unwrap().unwrap(), vec!["draft.png"]);
    }

    #[test]
    fn publishing_clears_only_the_matching_composer_checkpoint() {
        use crate::{command_state::CommandState, commands::notes, db::CreateNoteInput};

        let state = crate::test_state();
        *state.master_key.lock().unwrap() = Some(vec![7; 32]);
        let html = "<p>newer composer text</p>";
        stage(
            &state,
            vec![NoteDraft {
                base_revision: None,
                id: COMPOSER_ID.into(),
                input: UpdateNoteInput {
                    title: String::new(),
                    content_html: html.into(),
                    category: None,
                },
            }],
        )
        .unwrap();
        let publish = |body: &str| {
            notes::create_note(
                CommandState::from_ref(&state),
                CreateNoteInput {
                    title: "note".into(),
                    content_html: body.into(),
                    category: None,
                },
                Some(true),
            )
            .unwrap()
        };
        publish("<p>older composer text</p>");
        assert_eq!(recover(&state).unwrap()[0].input.content_html, html);
        publish(html);
        assert!(recover(&state).unwrap().is_empty());
        assert_eq!(state.db.lock().unwrap().list_all_notes().unwrap().len(), 2);
    }

    #[test]
    fn encrypted_note_drafts_require_both_application_and_note_unlock() {
        let state = crate::test_state();
        let key = vec![7; 32];
        *state.master_key.lock().unwrap() = Some(key.clone());
        let note = crate::services::note_service::create_note(
            &state.db.lock().unwrap(),
            crate::db::CreateNoteInput {
                title: "t".into(),
                content_html: "original".into(),
                category: None,
            },
        )
        .unwrap();
        state
            .db
            .lock()
            .unwrap()
            .set_note_lock(&note.id, "fixture-cipher", "iv", "wrap", "t", 2)
            .unwrap();
        let draft = NoteDraft {
            base_revision: None,
            id: note.id.clone(),
            input: UpdateNoteInput {
                title: "t".into(),
                content_html: "protected draft".into(),
                category: None,
            },
        };
        assert!(stage(&state, vec![draft.clone()]).is_err());
        state
            .note_keys
            .lock()
            .unwrap()
            .insert(note.id.clone(), vec![1; 32]);
        stage(&state, vec![draft]).unwrap();
        crate::commands::auth::clear_keys(&state).unwrap();
        assert!(recover(&state).is_err());
        *state.master_key.lock().unwrap() = Some(key);
        assert!(recover(&state).unwrap().is_empty());
        state
            .note_keys
            .lock()
            .unwrap()
            .insert(note.id.clone(), vec![1; 32]);
        assert_eq!(
            recover(&state).unwrap()[0].input.content_html,
            "protected draft"
        );
        state.db.lock().unwrap().delete_note(&note.id).unwrap();
        assert!(
            recover(&state).unwrap().is_empty(),
            "deleted notes must never be resurrected"
        );
    }
    #[test]
    fn lock_keeps_ciphertext_and_old_save_cannot_erase_new_edit() {
        let state = crate::test_state();
        let key = vec![7; 32];
        *state.master_key.lock().unwrap() = Some(key.clone());
        let note = crate::services::note_service::create_note(
            &state.db.lock().unwrap(),
            crate::db::CreateNoteInput {
                title: "t".into(),
                content_html: "original".into(),
                category: None,
            },
        )
        .unwrap();
        let old = UpdateNoteInput {
            title: "t".into(),
            content_html: "unsaved-old".into(),
            category: None,
        };
        let mut new = old.clone();
        new.content_html = "unsaved-new".into();
        stage(
            &state,
            vec![NoteDraft {
                base_revision: None,
                id: note.id.clone(),
                input: new.clone(),
            }],
        )
        .unwrap();
        state
            .note_drafts
            .lock()
            .unwrap()
            .saved(&state.db.lock().unwrap(), &note.id, &old, &key, None)
            .unwrap();
        crate::commands::auth::clear_keys(&state).unwrap();
        assert!(recover(&state).is_err());
        let raw = state
            .db
            .lock()
            .unwrap()
            .get_meta(META_KEY)
            .unwrap()
            .unwrap();
        assert!(!raw.contains("unsaved-new"));
        *state.master_key.lock().unwrap() = Some(key.clone());
        assert_eq!(recover(&state).unwrap()[0].input, new);
        state
            .note_drafts
            .lock()
            .unwrap()
            .saved(&state.db.lock().unwrap(), &note.id, &new, &key, None)
            .unwrap();
        assert!(recover(&state).unwrap().is_empty());
    }
}
