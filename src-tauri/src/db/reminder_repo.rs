use rusqlite::{params, Row};
use serde::Serialize;

use super::Database;
use crate::error::AppError;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteReminder {
    pub note_id: String,
    pub task_id: String,
    pub rule: String,
    pub anchor: String,
    pub next_at: Option<i64>,
    pub pending_at: Option<i64>,
}

fn reminder(row: &Row<'_>) -> rusqlite::Result<NoteReminder> {
    Ok(NoteReminder {
        note_id: row.get(0)?,
        task_id: row.get(1)?,
        rule: row.get(2)?,
        anchor: row.get(3)?,
        next_at: row.get(4)?,
        pending_at: row.get(5)?,
    })
}

impl Database {
    pub fn list_reminders(&self) -> Result<Vec<NoteReminder>, AppError> {
        let mut stmt = self.conn.prepare(
            "SELECT note_id, task_id, rule, anchor, next_at, pending_at FROM note_reminders
             ORDER BY pending_at IS NULL, COALESCE(pending_at, next_at), note_id, task_id",
        )?;
        let rows = stmt.query_map([], reminder)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn due_reminders(&self, now: i64) -> Result<Vec<NoteReminder>, AppError> {
        let mut stmt = self.conn.prepare(
            "SELECT note_id, task_id, rule, anchor, next_at, pending_at FROM note_reminders
             WHERE next_at <= ?1 ORDER BY next_at",
        )?;
        let rows = stmt.query_map([now], reminder)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn pending_reminder_count(&self) -> Result<usize, AppError> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM note_reminders WHERE pending_at IS NOT NULL",
            [],
            |row| row.get(0),
        )?)
    }

    pub fn save_reminder(&self, item: &NoteReminder, checked: bool) -> Result<(), AppError> {
        self.conn.execute(
            "INSERT INTO note_reminders (note_id, task_id, rule, anchor, next_at, checked)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(note_id, task_id) DO UPDATE SET rule=excluded.rule, anchor=excluded.anchor,
                 next_at=excluded.next_at, pending_at=NULL, checked=excluded.checked",
            params![
                item.note_id,
                item.task_id,
                item.rule,
                item.anchor,
                item.next_at,
                checked
            ],
        )?;
        Ok(())
    }

    pub fn advance_reminder(
        &self,
        item: &NoteReminder,
        next_at: Option<i64>,
    ) -> Result<(), AppError> {
        self.conn.execute(
            "UPDATE note_reminders SET pending_at=?3, next_at=?4 WHERE note_id=?1 AND task_id=?2",
            params![item.note_id, item.task_id, item.next_at, next_at],
        )?;
        Ok(())
    }

    pub fn remove_reminder(&self, note_id: &str, task_id: &str) -> Result<(), AppError> {
        self.conn.execute(
            "DELETE FROM note_reminders WHERE note_id=?1 AND task_id=?2",
            params![note_id, task_id],
        )?;
        Ok(())
    }

    pub fn complete_reminder(
        &self,
        note_id: &str,
        task_id: &str,
        pending_at: i64,
    ) -> Result<(), AppError> {
        self.conn.execute(
            "DELETE FROM note_reminders WHERE note_id=?1 AND task_id=?2 AND pending_at=?3 AND rule='once'",
            params![note_id, task_id, pending_at],
        )?;
        self.conn.execute(
            "UPDATE note_reminders SET pending_at=NULL WHERE note_id=?1 AND task_id=?2 AND pending_at=?3",
            params![note_id, task_id, pending_at],
        )?;
        Ok(())
    }

    pub fn reconcile_reminders(&self, note_id: &str, html: &str) -> Result<(), AppError> {
        let mut stmt = self
            .conn
            .prepare("SELECT task_id, rule, checked FROM note_reminders WHERE note_id=?1")?;
        let reminders = stmt
            .query_map([note_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        if reminders.is_empty() {
            return Ok(());
        }
        let tasks = crate::services::note_reminders::read_tasks(html);
        for (task_id, rule, was_checked) in reminders {
            let Some(task) = tasks.get(&task_id) else {
                self.remove_reminder(note_id, &task_id)?;
                continue;
            };
            if task.checked && rule == "once" {
                self.remove_reminder(note_id, &task_id)?;
            } else if task.checked != was_checked {
                self.conn.execute(
                    "UPDATE note_reminders SET checked=?3,
                         pending_at=CASE WHEN ?3 THEN NULL ELSE pending_at END
                     WHERE note_id=?1 AND task_id=?2",
                    params![note_id, task_id, task.checked],
                )?;
            }
        }
        Ok(())
    }
}
