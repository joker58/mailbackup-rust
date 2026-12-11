use chrono::Utc;

use mailbackup_core::{Result, ScheduleSpec, Settings};

use crate::db::{db_err, ts, Database};

const SETTINGS_KEY: &str = "app";
const SCHEDULE_KEY: &str = "default";

impl Database {
    pub async fn load_settings(&self) -> Result<Option<Settings>> {
        let row: Option<String> =
            sqlx::query_scalar("SELECT value_json FROM settings WHERE key = ?")
                .bind(SETTINGS_KEY)
                .fetch_optional(self.pool())
                .await
                .map_err(db_err)?;
        match row {
            Some(json) => Ok(serde_json::from_str(&json).ok()),
            None => Ok(None),
        }
    }

    pub async fn save_settings(&self, settings: &Settings) -> Result<()> {
        let json = serde_json::to_string(settings)?;
        sqlx::query(
            "INSERT INTO settings (key, value_json, updated_at) VALUES (?, ?, ?) \
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, \
             updated_at = excluded.updated_at",
        )
        .bind(SETTINGS_KEY)
        .bind(json)
        .bind(ts(Utc::now()))
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn save_schedule(&self, spec: &ScheduleSpec) -> Result<()> {
        let json = serde_json::to_string(spec)?;
        sqlx::query(
            "INSERT INTO schedules (id, spec_json, enabled) VALUES (?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET spec_json = excluded.spec_json, \
             enabled = excluded.enabled",
        )
        .bind(SCHEDULE_KEY)
        .bind(json)
        .bind(if spec.enabled { 1_i64 } else { 0_i64 })
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn load_schedule(&self) -> Result<Option<ScheduleSpec>> {
        let row: Option<String> =
            sqlx::query_scalar("SELECT spec_json FROM schedules WHERE id = ?")
                .bind(SCHEDULE_KEY)
                .fetch_optional(self.pool())
                .await
                .map_err(db_err)?;
        Ok(row.and_then(|json| serde_json::from_str(&json).ok()))
    }

    pub async fn get_setting_raw(&self, key: &str) -> Result<Option<String>> {
        sqlx::query_scalar("SELECT value_json FROM settings WHERE key = ?")
            .bind(key)
            .fetch_optional(self.pool())
            .await
            .map_err(db_err)
    }

    pub async fn set_setting_raw(&self, key: &str, value: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO settings (key, value_json, updated_at) VALUES (?, ?, ?) \
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, \
             updated_at = excluded.updated_at",
        )
        .bind(key)
        .bind(value)
        .bind(ts(Utc::now()))
        .execute(self.pool())
        .await
        .map_err(db_err)?;
        Ok(())
    }
}
