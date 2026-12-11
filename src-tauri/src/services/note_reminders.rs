use std::cell::RefCell;
use std::collections::HashMap;

use chrono::{Datelike, Days, Local, Months, NaiveDateTime, TimeDelta, TimeZone, Weekday};
use html5ever::tokenizer::{
    BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::db::{reminder_repo::NoteReminder, Database};
use crate::{error::AppError, AppState};

pub const CHANGED_EVENT: &str = "note-reminders:changed";
pub const OPEN_EVENT: &str = "note-reminders:open";
pub const ANCHOR_FORMAT: &str = "%Y-%m-%dT%H:%M";

#[derive(Default)]
pub struct Task {
    pub checked: bool,
    pub text: String,
}

#[derive(Default)]
struct TaskReader {
    items: HashMap<String, Task>,
    list_items: Vec<Option<String>>,
}

#[derive(Default)]
struct TaskSink(RefCell<TaskReader>);

impl TokenSink for TaskSink {
    type Handle = ();

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let mut reader = self.0.borrow_mut();
        match token {
            Token::TagToken(tag) if tag.name.as_ref() == "li" => match tag.kind {
                TagKind::StartTag => {
                    let attr = |name: &str| {
                        tag.attrs
                            .iter()
                            .find(|attr| attr.name.local.as_ref() == name)
                            .map(|attr| attr.value.as_ref())
                    };
                    let id = attr("data-task-id")
                        .filter(|id| {
                            attr("data-type") == Some("taskItem")
                                && uuid::Uuid::parse_str(id).is_ok()
                                && !reader.items.contains_key(*id)
                        })
                        .map(str::to_owned);
                    if let Some(id) = &id {
                        reader.items.insert(
                            id.clone(),
                            Task {
                                checked: attr("data-checked") == Some("true"),
                                ..Task::default()
                            },
                        );
                    }
                    reader.list_items.push(id);
                }
                TagKind::EndTag => {
                    reader.list_items.pop();
                }
            },
            Token::CharacterTokens(text) => {
                if let Some(Some(id)) = reader.list_items.last() {
                    let id = id.clone();
                    let task = reader
                        .items
                        .get_mut(&id)
                        .expect("task added at opening tag");
                    let remaining = 480usize.saturating_sub(task.text.len());
                    task.text.extend(text.chars().take(remaining));
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

pub fn read_tasks(html: &str) -> HashMap<String, Task> {
    let input = BufferQueue::default();
    input.push_back(html.into());
    let tokenizer = Tokenizer::new(TaskSink::default(), TokenizerOpts::default());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.0.into_inner().items
}

/// Use local calendar dates so a daily 09:00 reminder stays at 09:00 across DST.
pub fn next_occurrence(rule: &str, anchor: NaiveDateTime, after: i64) -> Option<i64> {
    let now = Local.timestamp_millis_opt(after).single()?;
    let mut date = anchor.date().max(now.date_naive());
    loop {
        let candidate = match rule {
            "once" => anchor.date(),
            "daily" => date,
            "weekdays" => match date.weekday() {
                Weekday::Sat => date.checked_add_days(Days::new(2))?,
                Weekday::Sun => date.succ_opt()?,
                _ => date,
            },
            "weekly" => {
                let offset = (anchor.weekday().num_days_from_monday() + 7
                    - date.weekday().num_days_from_monday())
                    % 7;
                date.checked_add_days(Days::new(u64::from(offset)))?
            }
            "monthly" => {
                let first = date.with_day(1)?;
                let last = first.checked_add_months(Months::new(1))?.pred_opt()?;
                first.with_day(anchor.day().min(last.day()))?
            }
            _ => return None,
        };
        if candidate >= anchor.date() {
            let wall_time = candidate.and_time(anchor.time());
            // On a spring-forward gap, use the first valid minute that morning.
            let resolved = (0..=180).find_map(|minutes| {
                let local = wall_time.checked_add_signed(TimeDelta::minutes(minutes))?;
                Local
                    .from_local_datetime(&local)
                    .earliest()
                    .map(|time| time.timestamp_millis())
            });
            if let Some(time) = resolved.filter(|time| *time > after) {
                return Some(time);
            }
        }
        match rule {
            "once" => return None,
            "monthly" => date = date.with_day(1)?.checked_add_months(Months::new(1))?,
            _ => date = candidate.succ_opt()?,
        }
    }
}

pub fn process_due(db: &Database, now: i64) -> Result<Vec<NoteReminder>, AppError> {
    let due = db.due_reminders(now)?;
    if !due.is_empty() {
        db.note_write_transaction(|| {
            for item in &due {
                let next = if item.rule == "once" {
                    None
                } else {
                    let anchor = NaiveDateTime::parse_from_str(&item.anchor, ANCHOR_FORMAT)
                        .map_err(|err| AppError::Database(err.to_string()))?;
                    next_occurrence(&item.rule, anchor, now)
                };
                db.advance_reminder(item, next)?;
            }
            Ok(())
        })?;
    }
    Ok(due)
}

fn tick(app: &AppHandle) -> Result<(usize, bool), AppError> {
    let state = app.state::<AppState>();
    let master = state.master_key.lock().map_err(|_| AppError::NotUnlocked)?;
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("lock error".into()))?;
    if db.get_meta("notes_enabled")?.as_deref() == Some("false") {
        return Ok((0, false));
    }
    let due = process_due(&db, chrono::Utc::now().timestamp_millis())?;
    let label = match due.as_slice() {
        [item] if master.is_some() => db
            .get_note(&item.note_id)?
            .filter(|note| !note.encrypted)
            .and_then(|note| read_tasks(&note.content_html).remove(&item.task_id))
            .map(|task| task.text.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|text| !text.is_empty())
            .map(|text| text.chars().take(100).collect::<String>()),
        _ => None,
    };
    let count = db.pending_reminder_count()?;
    // Submit while the session guard is held so a concurrent lock cannot expose a task label.
    if !due.is_empty() {
        let body = label.unwrap_or_else(|| format!("有 {} 条待办提醒已到期", due.len()));
        if let Err(err) = app
            .notification()
            .builder()
            .title("Desko 待办提醒")
            .body(body)
            .show()
        {
            eprintln!("[待办提醒] 桌面通知发送失败：{err}");
        }
    }
    Ok((count, !due.is_empty()))
}

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut timer = tokio::time::interval(std::time::Duration::from_secs(2));
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut previous_count = None;
        loop {
            timer.tick().await;
            let (count, due) = match tick(&app) {
                Ok(result) => result,
                Err(err) => {
                    eprintln!("[待办提醒] 读取提醒失败：{err}");
                    continue;
                }
            };
            if previous_count != Some(count) || due {
                let _ = app.emit(CHANGED_EVENT, count);
                previous_count = Some(count);
            }
            crate::commands::note_reminders::sync_reminder_hud(&app, count).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db::CreateNoteInput, services::note_service};

    const ID: &str = "57743d6d-49d2-4a4a-b20f-027d5d09752d";

    fn local(value: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(value, ANCHOR_FORMAT).unwrap()
    }

    fn timestamp(value: &str) -> i64 {
        Local
            .from_local_datetime(&local(value))
            .earliest()
            .unwrap()
            .timestamp_millis()
    }

    fn task_html(checked: bool, label: &str) -> String {
        format!("<ul data-type=\"taskList\"><li data-type=\"taskItem\" data-task-id=\"{ID}\" data-checked=\"{checked}\"><div><p>{label}</p></div></li></ul>")
    }

    #[test]
    fn calendar_repeat_preserves_the_anchor() {
        let anchor = local("2027-01-31T09:00");
        assert_eq!(
            next_occurrence("monthly", anchor, timestamp("2027-02-28T08:59")),
            Some(timestamp("2027-02-28T09:00"))
        );
        assert_eq!(
            next_occurrence("monthly", anchor, timestamp("2027-02-28T09:00")),
            Some(timestamp("2027-03-31T09:00"))
        );
        assert_eq!(
            next_occurrence("weekly", anchor, timestamp("2027-02-07T09:00")),
            Some(timestamp("2027-02-14T09:00"))
        );
        assert_eq!(
            next_occurrence("weekdays", anchor, timestamp("2027-01-31T00:00")),
            Some(timestamp("2027-02-01T09:00"))
        );
    }

    #[test]
    fn reminders_survive_text_edits_and_coalesce_missed_occurrences() {
        let db = Database::new(":memory:").unwrap();
        let note = note_service::create_note(
            &db,
            CreateNoteInput {
                title: "项目".into(),
                content_html: task_html(false, "发布 &amp; 验收"),
                category: None,
            },
        )
        .unwrap();
        assert_eq!(read_tasks(&note.content_html)[ID].text, "发布 & 验收");
        let anchor = "2027-02-01T09:00";
        db.save_reminder(
            &NoteReminder {
                note_id: note.id.clone(),
                task_id: ID.into(),
                rule: "daily".into(),
                anchor: anchor.into(),
                next_at: Some(timestamp(anchor)),
                pending_at: None,
            },
            false,
        )
        .unwrap();

        db.reconcile_reminders(&note.id, &task_html(false, "发送新构建"))
            .unwrap();
        let now = timestamp("2027-02-05T10:00");
        assert_eq!(process_due(&db, now).unwrap().len(), 1);
        assert!(process_due(&db, now).unwrap().is_empty());
        db.complete_reminder(&note.id, ID, timestamp(anchor))
            .unwrap();
        let reminders = db.list_reminders().unwrap();
        assert_eq!(reminders[0].pending_at, None);
        assert_eq!(reminders[0].next_at, Some(timestamp("2027-02-06T09:00")));

        assert_eq!(
            process_due(&db, timestamp("2027-02-06T09:00"))
                .unwrap()
                .len(),
            1
        );
        db.reconcile_reminders(&note.id, &task_html(true, "发送新构建"))
            .unwrap();
        assert_eq!(db.pending_reminder_count().unwrap(), 0);
        assert_eq!(
            db.list_reminders().unwrap()[0].next_at,
            Some(timestamp("2027-02-07T09:00"))
        );
        db.reconcile_reminders(&note.id, "<p>已移除待办</p>")
            .unwrap();
        assert!(db.list_reminders().unwrap().is_empty());
    }

    #[test]
    fn one_time_reminders_end_on_checkbox_and_note_deletion() {
        let db = Database::new(":memory:").unwrap();
        let note = note_service::create_note(
            &db,
            CreateNoteInput {
                title: "项目".into(),
                content_html: task_html(false, "发布"),
                category: None,
            },
        )
        .unwrap();
        let anchor = "2027-02-01T09:00";
        let item = NoteReminder {
            note_id: note.id.clone(),
            task_id: ID.into(),
            rule: "once".into(),
            anchor: anchor.into(),
            next_at: Some(timestamp(anchor)),
            pending_at: None,
        };
        db.save_reminder(&item, false).unwrap();
        db.reconcile_reminders(&note.id, &task_html(true, "发布"))
            .unwrap();
        assert!(process_due(&db, timestamp(anchor)).unwrap().is_empty());
        db.save_reminder(&item, false).unwrap();
        process_due(&db, timestamp(anchor)).unwrap();
        db.delete_note(&note.id).unwrap();
        assert_eq!(db.pending_reminder_count().unwrap(), 0);
    }
}
