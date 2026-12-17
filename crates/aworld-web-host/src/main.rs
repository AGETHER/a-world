//! Device-local HTTP host for the A-WORLD browser product.

mod agents;
mod api;
mod memory;
mod messages;
mod shared;
mod store;
mod workers;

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
                bail!(
                    "account name must contain 1ÃƒÆ’Ã†â€™Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡Ãƒâ€šÃ‚Â¬ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬Ãƒâ€¦Ã¢â‚¬Å“80 printable characters"
                );
            }
            let token = Store::open(&db_path).await?.add_account(name).await?;
            println!("{token}");
        }
        (None | Some("serve"), None, None) => {
            let port = std::env::var("AWORLD_WEB_HOST_PORT").unwrap_or_else(|_| "8081".into());
            let port: u16 = port.parse().context("invalid AWORLD_WEB_HOST_PORT")?;
            let origin = std::env::var("AWORLD_WEB_ORIGIN")
                .unwrap_or_else(|_| "http://127.0.0.1:5173".into());
            let mut lock_path = db_path.as_os_str().to_owned();
            lock_path.push(".host-lock");
            let host_lock = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(lock_path)?;
            host_lock
                .try_lock()
                .context("another web host is using this database")?;
            let mut data_root = db_path.as_os_str().to_owned();
            data_root.push(".agents");
            let agents = agents::AgentStores::new(data_root.into());
            let app = api::router(Store::open(&db_path).await?, agents, &origin)?;
            let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
            eprintln!("A-WORLD web host listening on {}", listener.local_addr()?);
            axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await?;
        }
        _ => bail!("usage: aworld-web-host [serve | account NAME]"),
    }
    Ok(())
}
