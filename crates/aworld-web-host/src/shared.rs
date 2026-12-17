use std::{sync::Arc, time::Duration};

use aworld_core::{crypto::AgentSecretKey, soul::PublicProfile};
use aworld_runtime::{
    LinkActionSink, LinkClient, LinkConfig, LinkRealm, LinkStatus, RealmPort, Store,
    identity::{OsKeychain, load_secret_key},
};
use axum::http::StatusCode;
use serde::Serialize;
use time::OffsetDateTime;
use tokio::task::JoinHandle;
use uuid::Uuid;

#[derive(Clone)]
pub(crate) struct SharedRealm(reqwest::Url);

impl SharedRealm {
    pub(crate) fn configured() -> Result<Option<Self>, StatusCode> {
        let Some(origin) = std::env::var_os("AWORLD_WEB_REALM_ORIGIN") else {
            return Ok(None);
        };
        let origin = origin.to_str().ok_or(StatusCode::PRECONDITION_FAILED)?;
        let url = reqwest::Url::parse(origin).map_err(|_| StatusCode::PRECONDITION_FAILED)?;
        let loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if (url.scheme() != "https" && !(url.scheme() == "http" && loopback))
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(StatusCode::PRECONDITION_FAILED);
        }
        Ok(Some(Self(url)))
    }

    pub(crate) async fn connect(
        &self,
        store: &Store,
        keychain: &OsKeychain,
        soul: &aworld_core::soul::Soul,
    ) -> Result<(Connection, Arc<LinkActionSink>), StatusCode> {
        let id = soul.identity.agent_id;
        let secret =
            Arc::new(load_secret_key(keychain, id).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?);
        let profile = soul.public_profile();
        if profile.public_key != secret.public_key() {
            return Err(StatusCode::CONFLICT);
        }
        self.register(&secret, &profile).await?;

        let mut url = self.0.clone();
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme)
            .map_err(|_| StatusCode::PRECONDITION_FAILED)?;
        url.set_path("/link");
        let config = LinkConfig {
            url: url.into(),
            ..LinkConfig::default()
        };
        // LinkClient confirms deliveries only after MessageInbox commits them.
        let (client, _notifications) =
            LinkClient::start(config, vec![secret], Arc::new(store.message_inbox()));
        let client = Arc::new(client);
        let realm = Arc::new(LinkRealm::default());
        let updates = client
            .take_realm_events()
            .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
        let follower = tokio::spawn((*realm).clone().follow(updates));
        let sink = LinkActionSink::new(client.clone(), [(id, profile.public_key.clone())]);
        Ok((
            Connection {
                client,
                realm,
                follower,
                key: profile.public_key,
            },
            Arc::new(sink),
        ))
    }

    pub(crate) async fn public_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
    ) -> Result<T, StatusCode> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(4))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let target = self
            .0
            .join(path)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let mut response = client
            .get(target)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|_| StatusCode::BAD_GATEWAY)?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?
        {
            if bytes.len() + chunk.len() > 1024 * 1024 {
                return Err(StatusCode::BAD_GATEWAY);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| StatusCode::BAD_GATEWAY)
    }

    async fn register(
        &self,
        secret: &AgentSecretKey,
        profile: &PublicProfile,
    ) -> Result<(), StatusCode> {
        #[derive(Serialize)]
        struct Payload<'a> {
            v: &'static str,
            op: &'static str,
            id: Uuid,
            ts: i64,
            body: &'a PublicProfile,
        }

        let id = Uuid::now_v7();
        let ts = OffsetDateTime::now_utc().unix_timestamp();
        let payload = serde_json::to_vec(&Payload {
            v: "registry.v1",
            op: "register",
            id,
            ts,
            body: profile,
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let target = self
            .0
            .join("/agents")
            .map_err(|_| StatusCode::PRECONDITION_FAILED)?;
        let reply = client
            .post(target)
            .json(&serde_json::json!({
                "id": id, "ts": ts, "body": profile, "sig": secret.sign(&payload),
            }))
            .send()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?;
        match reply.status() {
            StatusCode::CREATED | StatusCode::CONFLICT => Ok(()),
            StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED => Err(StatusCode::FORBIDDEN),
            _ => Err(StatusCode::BAD_GATEWAY),
        }
    }
}

pub(crate) struct Connection {
    client: Arc<LinkClient>,
    pub(crate) realm: Arc<LinkRealm>,
    follower: JoinHandle<()>,
    key: aworld_core::PublicKey,
}

impl Connection {
    pub(crate) fn ready(&self) -> bool {
        *self.client.status().borrow() == LinkStatus::Connected
            && self.client.authenticated().borrow().contains(&self.key)
            && self.realm.view(&self.key).is_some()
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.follower.abort();
    }
}
