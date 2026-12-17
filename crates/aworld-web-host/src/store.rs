use std::path::Path;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use uuid::Uuid;

const SESSION_SECONDS: i64 = 12 * 60 * 60;

#[derive(Clone)]
pub(crate) struct Store(SqlitePool);

#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct Session {
    pub(crate) account: String,
    pub(crate) workspace_id: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
pub(crate) struct Workspace {
    pub(crate) id: String,
    pub(crate) name: String,
}

fn new_token() -> anyhow::Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("secure random generator failed"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

pub(crate) fn valid_token(token: &str) -> bool {
    token.len() == 43
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub(crate) fn valid_name(name: &str) -> bool {
    (1..=80).contains(&name.chars().count()) && name.chars().all(|c| !c.is_control())
}

pub(crate) fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

impl Store {
    pub(crate) async fn open(path: &Path) -> anyhow::Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        sqlx::migrate!().run(&pool).await?;
        Ok(Self(pool))
    }

    pub(crate) async fn workspace_ids(&self) -> anyhow::Result<Vec<Uuid>> {
        let check: String = sqlx::query_scalar("PRAGMA quick_check(1)")
            .fetch_one(&self.0)
            .await?;
        anyhow::ensure!(check == "ok", "workspace catalog integrity check failed");
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM workspaces ORDER BY id")
            .fetch_all(&self.0)
            .await?;
        ids.iter()
            .map(|id| Uuid::parse_str(id).map_err(Into::into))
            .collect()
    }

    pub(crate) async fn close(self) {
        self.0.close().await;
    }

    pub(crate) async fn add_account(&self, name: &str) -> anyhow::Result<String> {
        let token = new_token()?;
        sqlx::query("INSERT INTO accounts (id, name, login_hash) VALUES (?, ?, ?)")
            .bind(Uuid::now_v7().to_string())
            .bind(name)
            .bind(hash(&token))
            .execute(&self.0)
            .await?;
        Ok(token)
    }

    pub(crate) async fn login(&self, login: &str, now: i64) -> anyhow::Result<Option<String>> {
        let token = new_token()?;
        let mut tx = self.0.begin().await?;
        sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let result = sqlx::query(
            "INSERT INTO sessions (token_hash, account_id, expires_at)
             SELECT ?, id, ? FROM accounts WHERE login_hash = ?",
        )
        .bind(hash(&token))
        .bind(now + SESSION_SECONDS)
        .bind(hash(login))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((result.rows_affected() == 1).then_some(token))
    }

    pub(crate) async fn session(&self, token: &str, now: i64) -> sqlx::Result<Option<Session>> {
        sqlx::query_as(
            "SELECT a.name AS account, s.workspace_id FROM sessions s
             JOIN accounts a ON s.account_id = a.id
             WHERE s.token_hash = ? AND s.expires_at > ?",
        )
        .bind(hash(token))
        .bind(now)
        .fetch_optional(&self.0)
        .await
    }

    pub(crate) async fn logout(&self, token: &str) -> sqlx::Result<()> {
        sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
            .bind(hash(token))
            .execute(&self.0)
            .await?;
        Ok(())
    }

    pub(crate) async fn list(&self, token: &str, now: i64) -> sqlx::Result<Vec<Workspace>> {
        sqlx::query_as(
            "SELECT w.id, w.name FROM workspaces w JOIN sessions s ON w.account_id = s.account_id
             WHERE s.token_hash = ? AND s.expires_at > ? ORDER BY w.name, w.id",
        )
        .bind(hash(token))
        .bind(now)
        .fetch_all(&self.0)
        .await
    }

    pub(crate) async fn create(
        &self,
        token: &str,
        name: &str,
        now: i64,
    ) -> sqlx::Result<Option<Workspace>> {
        let id = Uuid::now_v7().to_string();
        sqlx::query_as(
            "INSERT INTO workspaces (id, account_id, name)
             SELECT ?, account_id, ? FROM sessions WHERE token_hash = ? AND expires_at > ?
             RETURNING id, name",
        )
        .bind(id)
        .bind(name)
        .bind(hash(token))
        .bind(now)
        .fetch_optional(&self.0)
        .await
    }

    pub(crate) async fn owns(&self, token: &str, id: &str, now: i64) -> sqlx::Result<bool> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspaces w JOIN sessions s ON w.account_id = s.account_id
             WHERE w.id = ? AND s.token_hash = ? AND s.expires_at > ?)",
        ).bind(id).bind(hash(token)).bind(now).fetch_one(&self.0).await
    }

    pub(crate) async fn select(&self, token: &str, id: &str, now: i64) -> sqlx::Result<bool> {
        let result = sqlx::query(
            "UPDATE sessions SET workspace_id = ?
             WHERE token_hash = ? AND expires_at > ? AND EXISTS
             (SELECT 1 FROM workspaces w WHERE w.id = ? AND w.account_id = sessions.account_id)",
        )
        .bind(id)
        .bind(hash(token))
        .bind(now)
        .bind(id)
        .execute(&self.0)
        .await?;
        Ok(result.rows_affected() == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sessions_expire_and_workspace_ownership_is_enforced() -> anyhow::Result<()> {
        let store = Store::open(Path::new(":memory:")).await?;
        let alice_login = store.add_account("Alice").await?;
        let bob_login = store.add_account("Bob").await?;
        let alice = store
            .login(&alice_login, 100)
            .await?
            .expect("Alice session");
        let bob = store.login(&bob_login, 100).await?.expect("Bob session");
        let space = store.create(&alice, "Garden", 101).await?.expect("created");
        assert!(!store.select(&bob, &space.id, 101).await?);
        assert!(store.list(&bob, 101).await?.is_empty());
        assert!(store.select(&alice, &space.id, 101).await?);
        assert_eq!(
            store
                .session(&alice, 102)
                .await?
                .expect("Alice")
                .workspace_id,
            Some(space.id)
        );
        assert!(
            store
                .session(&alice, 100 + SESSION_SECONDS)
                .await?
                .is_none()
        );
        store.logout(&bob).await?;
        assert!(store.session(&bob, 102).await?.is_none());
        Ok(())
    }
}
