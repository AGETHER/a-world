//! End-to-end tests: the runtime's `LinkClient` against the gateway, two clients per test.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use aworld_core::crypto::{AgentSecretKey, SECRET_KEY_LEN};
use aworld_core::envelope::Kind;
use aworld_runtime::link::{Delivered, Inbox, LinkClient, LinkConfig, LinkStatus};
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use super::tests::MemoryStore;
use super::{Gateway, router};

const WAIT: Duration = Duration::from_secs(10);

fn key(seed: u8) -> Arc<AgentSecretKey> {
    Arc::new(AgentSecretKey::from_bytes(&[seed; SECRET_KEY_LEN]))
}

fn text(value: &str) -> Map<String, Value> {
    json!({ "text": value })
        .as_object()
        .cloned()
        .unwrap_or_default()
}

struct Server {
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl Server {
    async fn start(listener: tokio::net::TcpListener, store: MemoryStore) -> Self {
        let (inbound, mut accepted) = mpsc::channel(64);
        tokio::spawn(async move { while accepted.recv().await.is_some() {} });
        let (stop, stopped) = watch::channel(false);
        let gateway = Gateway::new(store, vec!["Plaza".into()], inbound).with_shutdown(stopped);
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router(gateway)).await;
        });
        Self { stop, task }
    }

    fn kill(self) {
        let _ = self.stop.send(true);
        self.task.abort();
    }
}

fn config(addr: SocketAddr) -> LinkConfig {
    LinkConfig {
        url: format!("ws://{addr}/link"),
        min_backoff: Duration::from_millis(50),
        max_backoff: Duration::from_millis(200),
        reply_timeout: Duration::from_secs(5),
        ..LinkConfig::default()
    }
}

async fn connected(client: &LinkClient) {
    let mut status = client.status();
    tokio::time::timeout(WAIT, status.wait_for(|s| *s == LinkStatus::Connected))
        .await
        .expect("client connects in time")
        .expect("status channel open");
}

async fn next(delivered: &mut mpsc::Receiver<Delivered>) -> Delivered {
    tokio::time::timeout(WAIT, delivered.recv())
        .await
        .expect("delivery in time")
        .expect("delivery channel open")
}

fn registered(agents: &[&Arc<AgentSecretKey>]) -> MemoryStore {
    let store = MemoryStore::default();
    for agent in agents {
        store.active.lock().unwrap().insert(agent.public_key().0);
    }
    store
}

#[tokio::test]
async fn online_delivery_reaches_the_inbox_within_a_second() {
    let (ada, mira) = (key(1), key(2));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = Server::start(listener, registered(&[&ada, &mira])).await;

    let (sender, _) = LinkClient::start(config(addr), vec![ada.clone()]);
    let (receiver, mut delivered) = LinkClient::start(config(addr), vec![mira.clone()]);
    connected(&sender).await;
    connected(&receiver).await;

    let started = std::time::Instant::now();
    let id = sender
        .send(
            &ada.public_key(),
            Kind::Message,
            Some(mira.public_key()),
            text("Hi, Mira"),
        )
        .await
        .unwrap();
    let message = next(&mut delivered).await;
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(message.envelope.id, id);
    assert_eq!(message.agent, mira.public_key());

    // The inbox turns it into agent-loop input (StepInput::messages).
    let inbox = Inbox::default();
    assert!(inbox.push(&message));
    let incoming = inbox.take(&mira.public_key());
    assert_eq!(incoming.len(), 1);
    assert_eq!(incoming[0].from, ada.public_key());
    assert_eq!(incoming[0].text, "Hi, Mira");
}

#[tokio::test]
async fn sleeping_agent_receives_queued_messages_on_wake() {
    let (ada, mira) = (key(1), key(2));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let store = registered(&[&ada, &mira]);
    let _server = Server::start(listener, store.clone()).await;

    let (sender, _) = LinkClient::start(config(addr), vec![ada.clone()]);
    connected(&sender).await;
    for line in ["first", "second"] {
        sender
            .send(
                &ada.public_key(),
                Kind::Message,
                Some(mira.public_key()),
                text(line),
            )
            .await
            .unwrap();
    }

    let (receiver, mut delivered) = LinkClient::start(config(addr), vec![mira.clone()]);
    let texts = [next(&mut delivered).await, next(&mut delivered).await]
        .map(|d| d.to_incoming().unwrap().text);
    assert_eq!(texts, ["first", "second"]);

    // The client confirmed both; nothing is left in the server queue.
    tokio::time::timeout(WAIT, async {
        while store.queued() > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("queue drained");
    drop(receiver);
}

#[tokio::test]
async fn client_reconnects_after_server_restart() {
    let (ada, mira) = (key(1), key(2));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let store = registered(&[&ada, &mira]);
    let server = Server::start(listener, store.clone()).await;

    let (sender, _) = LinkClient::start(config(addr), vec![ada.clone()]);
    let (receiver, mut delivered) = LinkClient::start(config(addr), vec![mira.clone()]);
    connected(&sender).await;
    connected(&receiver).await;

    server.kill();
    let mut status = sender.status();
    tokio::time::timeout(WAIT, status.wait_for(|s| *s == LinkStatus::Connecting))
        .await
        .expect("client notices the restart")
        .unwrap();

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    let _server = Server::start(listener, store).await;
    connected(&sender).await;
    connected(&receiver).await;

    sender
        .send(
            &ada.public_key(),
            Kind::Message,
            Some(mira.public_key()),
            text("back"),
        )
        .await
        .unwrap();
    assert_eq!(
        next(&mut delivered).await.to_incoming().unwrap().text,
        "back"
    );
}
