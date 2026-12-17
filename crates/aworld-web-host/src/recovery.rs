use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use sqlx::Connection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use uuid::Uuid;

use crate::{agents::AgentStores, store::Store};

pub(crate) fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value: OsString = path.as_os_str().to_owned();
    value.push(suffix);
    value.into()
}

pub(crate) fn exclusive(path: &Path) -> anyhow::Result<File> {
    let handle = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(with_suffix(path, ".host-lock"))?;
    handle
        .try_lock()
        .context("another web host operation is using this database")?;
    Ok(handle)
}

pub(crate) async fn recover(store: &Store, agents: &AgentStores) -> anyhow::Result<()> {
    let mut workspaces = 0;
    let mut blocked = 0;
    for workspace in store.workspace_ids().await? {
        if !agents.db_path(workspace).is_file() {
            continue;
        }
        workspaces += 1;
        blocked += agents.recover(workspace).await?;
    }
    eprintln!(
        "Workspace recovery: {workspaces} opened, {blocked} agents or pending births require attention."
    );
    Ok(())
}

pub(crate) async fn backup(path: &Path, dest: &Path) -> anyhow::Result<()> {
    if !path.is_file() || dest.exists() {
        bail!("the database must exist and the backup destination must be new");
    }
    let _guard = exclusive(path)?;
    let root = dest
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let root = root
        .canonicalize()
        .context("backup parent directory must already exist")?;
    let name = dest
        .file_name()
        .context("backup directory must have a name")?;
    let stage = root.join(format!(".aworld-backup-{}.partial", Uuid::now_v7()));
    std::fs::create_dir(&stage)?;
    let db_name = path.file_name().context("database must have a file name")?;
    let backed_up = stage.join(db_name);
    vacuum(path, &backed_up).await?;
    // Enumerate workspace IDs from the copied catalog, so all runtime databases
    // referenced by this backup belong to the same offline catalog snapshot.
    let store = Store::open(&backed_up).await?;
    let ids = store.workspace_ids().await?;
    store.close().await;
    let agent_root = with_suffix(path, ".agents");
    let backup_root = with_suffix(&backed_up, ".agents");
    for id in ids {
        let subdir = id.to_string();
        let source = agent_root
            .join(&subdir)
            .join(aworld_runtime::store::DB_FILE);
        if source.is_file() {
            let folder = backup_root.join(subdir);
            std::fs::create_dir_all(&folder)?;
            vacuum(&source, &folder.join(aworld_runtime::store::DB_FILE)).await?;
        }
    }
    let target = root.join(name);
    anyhow::ensure!(!target.exists(), "backup destination already exists");
    std::fs::rename(stage, target)?;
    println!("Offline SQLite backup created.");
    Ok(())
}

async fn vacuum(source: &Path, destination: &Path) -> anyhow::Result<()> {
    let options = SqliteConnectOptions::new().filename(source).read_only(true);
    let mut connection = SqliteConnection::connect_with(&options).await?;
    let destination = destination.to_str().context("backup path must be UTF-8")?;
    sqlx::query("VACUUM INTO ?")
        .bind(destination)
        .execute(&mut connection)
        .await?;
    connection.close().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn offline_backup_preserves_catalog_and_workspace_databases() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("web.sqlite");
        let dest = temp.path().join("backup");
        let store = Store::open(&path).await?;
        let key = store.add_account("Owner").await?;
        let session = store.login(&key, 1).await?.expect("session");
        let workspace = store
            .create(&session, "Garden", 2)
            .await?
            .expect("workspace");
        store.close().await;
        let runtime_dir = with_suffix(&path, ".agents").join(&workspace.id);
        aworld_runtime::Store::open(&runtime_dir)
            .await?
            .close()
            .await;

        let host = exclusive(&path)?;
        assert!(backup(&path, &dest).await.is_err());
        drop(host);
        backup(&path, &dest).await?;
        assert!(backup(&path, &dest).await.is_err());
        let copy = dest.join("web.sqlite");
        let store = Store::open(&copy).await?;
        assert!(store.owns(&session, &workspace.id, 3).await?);
        let copied_runtime = with_suffix(&copy, ".agents").join(&workspace.id);
        assert!(copied_runtime.join(aworld_runtime::store::DB_FILE).exists());
        assert!(
            aworld_runtime::Store::open(&copied_runtime)
                .await?
                .list_souls()
                .await?
                .is_empty()
        );
        store.close().await;
        Ok(())
    }
}
