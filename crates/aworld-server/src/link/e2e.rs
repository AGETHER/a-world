//! End-to-end tests: the runtime's `LinkClient` against the gateway, two clients per test.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use aworld_core::crypto::{AgentSecretKey, SECRET_KEY_LEN};
use aworld_core::envelope::Kind;
use aworld_runtime::link::{
    Delivered, DeliveryStore, Inbox, LinkClient, LinkConfig, LinkStatus, PersistFuture,
};
use aworld_runtime::{Persisted, StoreError};
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use super::tests::MemoryStore;
use super::{Gateway, router};

const WAIT: Duration = Duration::from_secs(10);

/// Client-side delivery store for these tests: remembers envelope IDs, and can refuse,
/// hold or hang deliveries to model a full disk, a slow write or a crash after the write.
#[derive(Default)]
pub(crate) struct TestDeliveries {
    pub(crate) seen: std::sync::Mutex<std::collections::HashSet<uuid::Uuid>>,
    /// Number of persists still to refuse.
    pub(crate) refuse: std::sync::atomic::AtomicU32,
    /// When set, each persist waits for a permit before it returns.
    pub(crate) gate: Option<Arc<tokio::sync::Semaphore>>,
    /// When set, a persist that stored the delivery never returns (crash after the write).
    pub(crate) hang_after_write: bool,
}

impl TestDeliveries {
    pub(crate) fn shared(&self) -> Arc<Self> {
        Arc::new(Self {
            seen: std::sync::Mutex::new(self.seen.lock().unwrap().clone()),
            ..Self::default()
        })
    }

    pub(crate) fn stored(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

impl DeliveryStore for TestDeliveries {
    fn persist<'a>(&'a self, delivered: &'a Delivered) -> PersistFuture<'a> {
        Box::pin(async move {
            if let Some(gate) = &self.gate {
                gate.acquire().await.unwrap().forget();
            }
            if self
                .refuse
                .try_update(
                    std::sync::atomic::Ordering::SeqCst,
                    std::sync::atomic::Ordering::SeqCst,
                    |n| n.checked_sub(1),
                )
                .is_ok()
            {
                return Err(StoreError::Corrupt("disk full"));
            }
            let new = self.seen.lock().unwrap().insert(delivered.envelope.id);
            if self.hang_after_write {
                std::future::pending::<()>().await;
            }
            Ok(if new {
                Persisted::New
            } else {
                Persisted::Duplicate
            })
        })
    }
}

fn deliveries() -> Arc<dyn DeliveryStore> {
    Arc::new(TestDeliveries::default())
}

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

    let (sender, _) = LinkClient::start(config(addr), vec![ada.clone()], deliveries());
    let (receiver, mut delivered) =
        LinkClient::start(config(addr), vec![mira.clone()], deliveries());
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

    let (sender, _) = LinkClient::start(config(addr), vec![ada.clone()], deliveries());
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

    let (receiver, mut delivered) =
        LinkClient::start(config(addr), vec![mira.clone()], deliveries());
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

    let (sender, _) = LinkClient::start(config(addr), vec![ada.clone()], deliveries());
    let (receiver, mut delivered) =
        LinkClient::start(config(addr), vec![mira.clone()], deliveries());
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

async fn queue_len(store: &MemoryStore, want: usize) {
    tokio::time::timeout(WAIT, async {
        while store.queued() != want {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("server queue reaches {want}, is {}", store.queued()));
}

/// Sends one direct message from `ada` to `mira` with a fresh sender client.
async fn send_one(
    addr: SocketAddr,
    ada: &Arc<AgentSecretKey>,
    mira: &Arc<AgentSecretKey>,
    line: &str,
) {
    let (sender, _) = LinkClient::start(config(addr), vec![ada.clone()], deliveries());
    connected(&sender).await;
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

#[tokio::test]
async fn delivery_is_confirmed_only_after_the_client_persisted_it() {
    let (ada, mira) = (key(1), key(2));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_store = registered(&[&ada, &mira]);
    let _server = Server::start(listener, server_store.clone()).await;
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let deliveries = Arc::new(TestDeliveries {
        gate: Some(gate.clone()),
        ..TestDeliveries::default()
    });
    let (receiver, mut delivered) =
        LinkClient::start(config(addr), vec![mira.clone()], deliveries.clone());
    connected(&receiver).await;

    send_one(addr, &ada, &mira, "hold on").await;
    // The write is still in progress: the server must keep its copy.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(server_store.queued(), 1);
    assert_eq!(deliveries.stored(), 0);

    gate.add_permits(1);
    assert_eq!(
        next(&mut delivered).await.to_incoming().unwrap().text,
        "hold on"
    );
    queue_len(&server_store, 0).await;
    assert_eq!(deliveries.stored(), 1);
}

#[tokio::test]
async fn a_delivery_that_cannot_be_persisted_stays_queued_and_returns_on_the_next_session() {
    let (ada, mira) = (key(1), key(2));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_store = registered(&[&ada, &mira]);
    let _server = Server::start(listener, server_store.clone()).await;
    let failing = Arc::new(TestDeliveries::default());
    failing
        .refuse
        .store(u32::MAX, std::sync::atomic::Ordering::SeqCst);
    let (receiver, mut delivered) =
        LinkClient::start(config(addr), vec![mira.clone()], failing.clone());
    connected(&receiver).await;

    send_one(addr, &ada, &mira, "please keep this").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(server_store.queued(), 1, "not confirmed");
    assert!(delivered.try_recv().is_err(), "not announced");

    // The app restarts with working storage; the server pushes the message again.
    drop(receiver);
    let (receiver, mut delivered) =
        LinkClient::start(config(addr), vec![mira.clone()], deliveries());
    connected(&receiver).await;
    assert_eq!(
        next(&mut delivered).await.to_incoming().unwrap().text,
        "please keep this"
    );
    queue_len(&server_store, 0).await;
}

#[tokio::test]
async fn a_crash_after_persisting_but_before_confirming_yields_one_stored_copy() {
    let (ada, mira) = (key(1), key(2));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_store = registered(&[&ada, &mira]);
    let _server = Server::start(listener, server_store.clone()).await;
    let crashing = Arc::new(TestDeliveries {
        hang_after_write: true,
        ..TestDeliveries::default()
    });
    let (receiver, _delivered) =
        LinkClient::start(config(addr), vec![mira.clone()], crashing.clone());
    connected(&receiver).await;

    send_one(addr, &ada, &mira, "once only").await;
    tokio::time::timeout(WAIT, async {
        while crashing.stored() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(server_store.queued(), 1, "the crash came before `received`");
    drop(receiver);

    // After the restart the same durable store sees the redelivery as a duplicate.
    let restarted = crashing.shared();
    let (receiver, mut delivered) =
        LinkClient::start(config(addr), vec![mira.clone()], restarted.clone());
    connected(&receiver).await;
    queue_len(&server_store, 0).await;
    assert_eq!(restarted.stored(), 1);
    assert!(
        tokio::time::timeout(Duration::from_millis(300), delivered.recv())
            .await
            .is_err(),
        "a duplicate is not announced again"
    );
}
