use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::http::Request;
use tower::ServiceExt;

use super::*;

#[tokio::test]
async fn record_retries_a_transient_append_failure() {
    let log = MemoryLog::default();
    log.append_failures.store(1, Ordering::Relaxed);
    let event = RealmEvent::Arrived {
        agent: key("ada"),
        location: "Plaza".into(),
    };

    let mut failures = 0;
    append(
        &log,
        &LogEvent::from_realm(&event, t(0)).unwrap(),
        &mut failures,
    )
    .await;
    assert_eq!(failures, 0);

    assert_eq!(log.events.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn record_counts_an_exhausted_append_and_continues_after_timeouts() {
    let mut log = MemoryLog::default();
    log.append_failures
        .store(u64::from(APPEND_ATTEMPTS), Ordering::Relaxed);
    log.hang_on_failure = true;
    let mut failures = 0;
    let events = [
        RealmEvent::Arrived {
            agent: key("ada"),
            location: "Plaza".into(),
        },
        RealmEvent::Arrived {
            agent: key("mira"),
            location: "Library".into(),
        },
    ];

    tokio::time::timeout(Duration::from_secs(3), async {
        for event in events {
            append(
                &log,
                &LogEvent::from_realm(&event, t(0)).unwrap(),
                &mut failures,
            )
            .await;
        }
    })
    .await
    .expect("stalled appends must time out");

    assert_eq!(failures, 1);
    let recorded = log.events.lock().unwrap();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].agent, key("mira"));
}

/// In-memory event log with the same filter semantics as the PostgreSQL store.
#[derive(Clone)]
pub(crate) struct MemoryLog {
    pub(crate) events: Arc<Mutex<Vec<LoggedEvent>>>,
    pub(crate) clock: Arc<Mutex<OffsetDateTime>>,
    append_failures: Arc<AtomicU64>,
    hang_on_failure: bool,
}

impl Default for MemoryLog {
    fn default() -> Self {
        Self {
            events: Arc::default(),
            clock: Arc::new(Mutex::new(OffsetDateTime::now_utc())),
            append_failures: Arc::default(),
            hang_on_failure: false,
        }
    }
}

impl EventLog for MemoryLog {
    async fn append(&self, event: &LogEvent) -> Result<i64, ()> {
        if self
            .append_failures
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |remaining| {
                remaining.checked_sub(1)
            })
            .is_ok()
        {
            if self.hang_on_failure {
                std::future::pending::<()>().await;
            }
            return Err(());
        }
        let mut events = self.events.lock().map_err(|_| ())?;
        let seq = events.last().map_or(1, |e| e.seq + 1);
        events.push(LoggedEvent {
            seq,
            kind: event.kind,
            agent: event.agent.clone(),
            location: event.location.clone(),
            from: event.from_location.clone(),
            to: event.recipient.clone(),
            text: event.text.clone(),
            at: event.at,
        });
        Ok(seq)
    }

    async fn query(&self, query: &EventQuery) -> Result<Vec<LoggedEvent>, ()> {
        Ok(self
            .events
            .lock()
            .map_err(|_| ())?
            .iter()
            .filter(|e| e.seq > query.after)
            .filter(|e| {
                query
                    .location
                    .as_ref()
                    .is_none_or(|l| e.location.as_ref() == Some(l) || e.from.as_ref() == Some(l))
            })
            .filter(|e| query.since.is_none_or(|t| e.at >= t))
            .filter(|e| query.until.is_none_or(|t| e.at < t))
            .take(query.limit as usize)
            .cloned()
            .collect())
    }

    async fn prune(&self, age: time::Duration) -> Result<u64, ()> {
        let cutoff = *self.clock.lock().map_err(|_| ())? - age;
        let mut events = self.events.lock().map_err(|_| ())?;
        let before = events.len();
        events.retain(|e| e.at >= cutoff);
        Ok((before - events.len()) as u64)
    }
}

fn key(name: &str) -> PublicKey {
    PublicKey(name.into())
}

fn t(minutes: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_765_000_000).unwrap() + time::Duration::minutes(minutes)
}

async fn get(app: &Router, uri: &str) -> (StatusCode, Option<EventPage>) {
    let response = app
        .clone()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).ok())
}

async fn seeded() -> MemoryLog {
    let log = MemoryLog::default();
    let events = [
        RealmEvent::Arrived {
            agent: key("ada"),
            location: "Plaza".into(),
        },
        RealmEvent::Said {
            agent: key("ada"),
            location: "Plaza".into(),
            text: "Hello!".into(),
        },
        RealmEvent::Moved {
            agent: key("ada"),
            from: "Plaza".into(),
            to: "Library".into(),
        },
        RealmEvent::Messaged {
            agent: key("ada"),
            to: key("mira"),
            text: "PRIVATE BODY".into(),
        },
        RealmEvent::ActionAccepted { agent: key("ada") },
        RealmEvent::Said {
            agent: key("mira"),
            location: "Workshop".into(),
            text: "Anyone?".into(),
        },
    ];
    let (mut writer, task) = Writer::spawn(log.clone(), std::future::pending());
    for (i, event) in events.iter().enumerate() {
        writer.record(event, t(i as i64));
    }
    drop(writer);
    task.await.unwrap();
    log
}

#[test]
fn message_bodies_and_acknowledgements_are_not_logged() {
    let messaged = RealmEvent::Messaged {
        agent: key("ada"),
        to: key("mira"),
        text: "secret".into(),
    };
    let entry = LogEvent::from_realm(&messaged, t(0)).unwrap();
    assert_eq!(entry.text, None);
    assert_eq!(entry.recipient, Some(key("mira")));
    assert!(LogEvent::from_realm(&RealmEvent::ActionAccepted { agent: key("a") }, t(0)).is_none());
    let rejected = RealmEvent::ActionRejected {
        agent: key("a"),
        reason: "x".into(),
    };
    assert!(LogEvent::from_realm(&rejected, t(0)).is_none());
}

#[tokio::test]
async fn query_by_location_includes_both_ends_of_a_move() {
    let log = seeded().await;
    let app = router(log.clone());
    let (status, page) = get(&app, "/events?location=Plaza").await;
    assert_eq!(status, StatusCode::OK);
    let kinds: Vec<_> = page.unwrap().events.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        [EventKind::Arrived, EventKind::Said, EventKind::Moved]
    );

    let (_, page) = get(&app, "/events?location=Library").await;
    assert_eq!(page.unwrap().events.len(), 1);
    // Wait acknowledgements are not stored; message bodies are not in the log at all.
    let all = log.events.lock().unwrap().clone();
    assert_eq!(all.len(), 5);
    assert!(
        all.iter()
            .all(|e| e.text.as_deref() != Some("PRIVATE BODY"))
    );
}

#[tokio::test]
async fn query_by_time_range_and_pages() {
    let app = router(seeded().await);
    let since = t(1)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let until = t(3)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let (_, page) = get(&app, &format!("/events?since={since}&until={until}")).await;
    let seqs: Vec<_> = page.unwrap().events.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, [2, 3]);

    let (_, first) = get(&app, "/events?limit=2").await;
    let first = first.unwrap();
    assert_eq!(first.events.len(), 2);
    let next = first.next.unwrap();
    let (_, second) = get(&app, &format!("/events?limit=2&after={next}")).await;
    let second = second.unwrap();
    assert_eq!(second.events[0].seq, 3);
    let (_, last) = get(
        &app,
        &format!("/events?limit=2&after={}", second.next.unwrap()),
    )
    .await;
    let last = last.unwrap();
    assert_eq!(last.events.len(), 1);
    assert_eq!(last.next, None);
}

#[tokio::test]
async fn bad_parameters_are_rejected() {
    let app = router(MemoryLog::default());
    for uri in [
        "/events?limit=0",
        "/events?limit=201",
        "/events?since=yesterday",
        "/events?after=-1",
        "/events?location=",
        "/events?colour=blue",
    ] {
        assert_eq!(get(&app, uri).await.0, StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[tokio::test]
async fn retention_deletes_old_events() {
    let log = seeded().await;
    *log.clock.lock().unwrap() = t(0) + time::Duration::days(30) + time::Duration::seconds(150);
    // Events at t(0)..t(5) minutes; a 30-day retention measured from "now" drops t(0)..t(2).
    let deleted = log.prune(time::Duration::days(30)).await.unwrap();
    assert_eq!(deleted, 3);
    assert_eq!(log.events.lock().unwrap().first().unwrap().seq, 4);
}

#[tokio::test]
async fn writer_counts_full_queue_drops_and_preserves_fifo() {
    let log = MemoryLog::default();
    let (mut writer, task) = Writer::spawn(log.clone(), std::future::pending());
    for i in 0..EVENT_WRITE_CAPACITY + 2 {
        writer.record(
            &RealmEvent::Arrived {
                agent: key(&i.to_string()),
                location: "Plaza".into(),
            },
            t(i as i64),
        );
    }
    assert_eq!(writer.drops.total, 2);
    drop(writer);
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();

    let recorded = log.events.lock().unwrap();
    assert_eq!(recorded.len(), EVENT_WRITE_CAPACITY);
    assert!(
        recorded
            .iter()
            .enumerate()
            .all(|(i, event)| event.at == t(i as i64))
    );
}
