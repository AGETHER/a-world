//! Device-local HTTP host for the A-WORLD browser product.

mod agents;
mod api;
mod memory;
mod messages;
mod providers;
mod recovery;
mod shared;
mod store;
mod workers;
mod world;

use std::net::Ipv4Addr;
use std::path::PathBuf;

use anyhow::{Context, bail};
use store::Store;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let db_path = PathBuf::from(
        std::env::var_os("AWORLD_WEB_DB").context("set AWORLD_WEB_DB to the local SQLite path")?,
    );
    match (args.next().as_deref(), args.next(), args.next()) {
        (Some("account"), Some(name), None) => {
            let name = name.trim();
            if !store::valid_name(name) {
                bail!("account name must contain 1 to 80 printable characters");
            }
            let _lock = recovery::exclusive(&db_path)?;
            let token = Store::open(&db_path).await?.add_account(name).await?;
            println!("{token}");
        }
        (None | Some("serve"), None, None) => {
            let port = std::env::var("AWORLD_WEB_HOST_PORT").unwrap_or_else(|_| "8081".into());
            let port: u16 = port.parse().context("invalid AWORLD_WEB_HOST_PORT")?;
            let origin = std::env::var("AWORLD_WEB_ORIGIN")
                .unwrap_or_else(|_| "http://127.0.0.1:5173".into());
            let _lock = recovery::exclusive(&db_path)?;
            let agents = agents::AgentStores::new(recovery::with_suffix(&db_path, ".agents"));
            let store = Store::open(&db_path).await?;
            recovery::recover(&store, &agents).await?;
            let keys = providers::ModelKeys::for_database(&db_path)?;
            let app = api::router(store, agents, keys, &origin)?;
            let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
            eprintln!("A-WORLD web host listening on {}", listener.local_addr()?);
            axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await?;
        }
        (Some("provider-key"), Some(slot), None) => {
            providers::ModelKeys::for_database(&db_path)?.save(&slot)?;
            println!("Provider key saved in the OS keychain.");
        }
        (Some("provider-check"), None, None) => {
            providers::ModelKeys::for_database(&db_path)?
                .smoke()
                .await?;
            println!("Chat and embedding requests succeeded.");
        }
        (Some("config-check"), None, None) => {
            let origin =
                std::env::var("AWORLD_WEB_ORIGIN").context("set the loopback deployment origin")?;
            api::validate_origin(&origin)?;
            anyhow::ensure!(db_path.is_file(), "provision the local database first");
            shared::SharedRealm::configured()
                .map_err(|_| anyhow::anyhow!("invalid AWORLD_WEB_REALM_ORIGIN"))?;
            if std::env::var_os("AWORLD_WEB_MODEL_URL").is_some() {
                providers::ModelKeys::for_database(&db_path)?.build()?;
            }
            println!("Browser host configuration is valid.");
        }
        (Some("backup"), Some(destination), None) => {
            recovery::backup(&db_path, std::path::Path::new(&destination)).await?;
        }
        _ => bail!(
            "usage: aworld-web-host [serve | account NAME | provider-key chat|embedding | provider-check | config-check | backup DIRECTORY]"
        ),
    }
    Ok(())
}
