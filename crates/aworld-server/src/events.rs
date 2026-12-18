//! Public realm event log (ARCHITECTURE §7, SECURITY §3/§4, MVP-24).
//!
//! Accepted realm events are stored so timelines and audits work after restarts. Only public
//! data is stored (SECURITY §2): public speech, moves, presence changes, and the fact that a
//! direct message was sent. **Direct message bodies are never stored here**; they live only in
//! the recipient's queue until delivery and on the agents' devices. Events older than the
//! retention period are deleted.

use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use aworld_core::PublicKey;
use aworld_realm::RealmEvent;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::config::{EVENT_WRITE_CAPACITY, WRITE_WARNING_INTERVAL};

/// Default number of days events are kept.
pub(crate) const DEFAULT_RETENTION_DAYS: u32 = 30;
const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 200;
const MAX_LOCATION_CHARS: usize = 40;
const APPEND_ATTEMPTS: u32 = 3;
const APPEND_TIMEOUT: Duration = Duration::from_millis(250);
const APPEND_BACKOFF: Duration = Duration::from_millis(10);
static NEXT_RECORD_SEQ: AtomicU64 = AtomicU64::new(1);

/// Kinds of logged events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EventKind {
    Moved,
    Said,
    Messaged,
    Arrived,
    Left,
}

impl EventKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Moved => "moved",
            Self::Said => "said",
            Self::Messaged => "messaged",
            Self::Arrived => "arrived",
            Self::Left => "left",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "moved" => Self::Moved,
            "said" => Self::Said,
            "messaged" => Self::Messaged,
            "arrived" => Self::Arrived,
            "left" => Self::Left,
            _ => return None,
        })
    }
}

/// One event to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LogEvent {
    pub kind: EventKind,
    pub agent: PublicKey,
    /// Where it happened; for `moved`, the destination.
    pub location: Option<String>,
    /// For `moved`, the origin.
    pub from_location: Option<String>,
    /// For `messaged`, the recipient.
    pub recipient: Option<PublicKey>,
    /// For `said`, the public text.
    pub text: Option<String>,
    pub at: OffsetDateTime,
}

impl LogEvent {
    /// The public record of a realm event, or `None` for events that are not logged
    /// (`wait` acknowledgements and rejections). Message bodies are dropped.
    pub(crate) fn from_realm(event: &RealmEvent, at: OffsetDateTime) -> Option<Self> {
        let base = |kind, agent: &PublicKey| Self {
            kind,
            agent: agent.clone(),
            location: None,
            from_location: None,
            recipient: None,
            text: None,
            at,
        };
        Some(match event {
            RealmEvent::Moved { agent, from, to } => Self {
                location: Some(to.clone()),
                from_location: Some(from.clone()),
                ..base(EventKind::Moved, agent)
            },
            RealmEvent::Said {
                agent,
                location,
                text,
            } => Self {
                location: Some(location.clone()),
                text: Some(text.clone()),
                ..base(EventKind::Said, agent)
            },
            RealmEvent::Messaged { agent, to, .. } => Self {
                recipient: Some(to.clone()),
                ..base(EventKind::Messaged, agent)
            },
            RealmEvent::Arrived { agent, location } => Self {
                location: Some(location.clone()),
                ..base(EventKind::Arrived, agent)
            },
            RealmEvent::Left { agent, location } => Self {
                location: Some(location.clone()),
                ..base(EventKind::Left, agent)
            },
            RealmEvent::ActionAccepted { .. } | RealmEvent::ActionRejected { .. } => return None,
        })
    }
}

/// A stored event as returned by the query API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LoggedEvent {
    pub seq: i64,
    #[serde(rename = "type")]
    pub kind: EventKind,
    pub agent: PublicKey,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub location: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub to: Option<PublicKey>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub text: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// Filters for [`EventLog::query`]. Results are ordered by `seq`, oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EventQuery {
    /// Events at this location; a move matches both its origin and destination.
    pub location: Option<String>,
    pub since: Option<OffsetDateTime>,
    pub until: Option<OffsetDateTime>,
    /// Only events with `seq` greater than this (pagination cursor).
    pub after: i64,
    pub limit: u32,
}

/// Storage for the public event log.
pub(crate) trait EventLog: Clone + Send + Sync + 'static {
    /// Stores `event` and returns its sequence number.
    fn append(&self, event: &LogEvent) -> impl Future<Output = Result<i64, ()>> + Send;
    /// Events matching `query`, oldest first.
    fn query(
        &self,
        query: &EventQuery,
    ) -> impl Future<Output = Result<Vec<LoggedEvent>, ()>> + Send;
    /// Deletes events older than `age`. Returns the number deleted.
    fn prune(&self, age: time::Duration) -> impl Future<Output = Result<u64, ()>> + Send;
}

pub(crate) fn router<L: EventLog>(log: L) -> Router {
    Router::new()
        .route("/events", get(list::<L>))
        .with_state(log)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    location: Option<String>,
    since: Option<String>,
    until: Option<String>,
    after: Option<i64>,
    limit: Option<u32>,
}

/// Body of `GET /events`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct EventPage {
    pub events: Vec<LoggedEvent>,
    /// Pass as `after` to get the next page; absent on the last page.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub next: Option<i64>,
}

fn bad_request(message: &'static str) -> Response {
    (StatusCode::BAD_REQUEST, message).into_response()
}

fn parse_time(value: Option<String>) -> Result<Option<OffsetDateTime>, ()> {
    value
        .map(|v| {
            OffsetDateTime::parse(&v, &time::format_description::well_known::Rfc3339)
                .map_err(|_| ())
        })
        .transpose()
}

async fn list<L: EventLog>(
    State(log): State<L>,
    params: Result<Query<Params>, axum::extract::rejection::QueryRejection>,
) -> Response {
    let Ok(Query(params)) = params else {
        return bad_request("unknown or malformed query parameter");
    };
    let limit = params.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return bad_request("limit must be between 1 and 200");
    }
    if params
        .location
        .as_ref()
        .is_some_and(|l| l.trim().is_empty() || l.chars().count() > MAX_LOCATION_CHARS)
    {
        return bad_request("location must be 1 to 40 characters");
    }
    let (Ok(since), Ok(until)) = (parse_time(params.since), parse_time(params.until)) else {
        return bad_request("since and until must be RFC 3339 timestamps");
    };
    let after = params.after.unwrap_or(0);
    if after < 0 {
        return bad_request("after must not be negative");
    }
    let query = EventQuery {
        location: params.location,
        since,
        until,
        after,
        limit,
    };
    match log.query(&query).await {
        Ok(events) => {
            let next = (events.len() == limit as usize)
                .then(|| events.last().map(|e| e.seq))
                .flatten();
            tracing::debug!(count = events.len(), "event log query");
            Json(EventPage { events, next }).into_response()
        }
        Err(()) => (StatusCode::INTERNAL_SERVER_ERROR, "event log query failed").into_response(),
    }
}

/// Bounded FIFO of public records, with one append (including retries) in flight.
pub(crate) struct Writer {
    tx: mpsc::Sender<LogEvent>,
    drops: WriteDrops,
}

impl Writer {
    pub(crate) fn spawn<L: EventLog>(
        log: L,
        deadline: impl Future<Output = ()> + Send + 'static,
    ) -> (Self, JoinHandle<()>) {
        let (tx, mut rx) = mpsc::channel(EVENT_WRITE_CAPACITY);
        let task = tokio::spawn(async move {
            let mut failures = 0;
            let mut in_flight = false;
            tokio::select! {
                biased;
                () = deadline => {
                    let event_log_shutdown_drops = rx.len() + usize::from(in_flight);
                    tracing::warn!(event_log_shutdown_drops, "public event writer drain timed out");
                }
                () = async {
                    while let Some(entry) = rx.recv().await {
                        in_flight = true;
                        append(&log, &entry, &mut failures).await;
                        in_flight = false;
                    }
                } => {}
            }
        });
        (
            Self {
                tx,
                drops: WriteDrops::default(),
            },
            task,
        )
    }

    pub(crate) fn record(&mut self, event: &RealmEvent, at: OffsetDateTime) {
        if let Some(entry) = LogEvent::from_realm(event, at)
            && self.tx.try_send(entry).is_err()
            && self.drops.increment()
        {
            tracing::warn!(
                event_log_queue_drops = self.drops.total,
                "public event writer queue unavailable; dropping records"
            );
        }
    }
}

/// Counts every loss while limiting repeated warnings for a given queue or writer.
#[derive(Default)]
pub(crate) struct WriteDrops {
    pub(crate) total: u64,
    last_warning: Option<Instant>,
}

impl WriteDrops {
    pub(crate) fn increment(&mut self) -> bool {
        self.total += 1;
        let now = Instant::now();
        let warn = self
            .last_warning
            .is_none_or(|last| now - last >= WRITE_WARNING_INTERVAL);
        if warn {
            self.last_warning = Some(now);
        }
        warn
    }
}

/// Retry this record before moving on to the next one.
async fn append<L: EventLog>(log: &L, entry: &LogEvent, failures: &mut u64) {
    // PostgreSQL only returns its public sequence after a successful insert.
    let record_seq = NEXT_RECORD_SEQ.fetch_add(1, Ordering::Relaxed);
    for attempt in 0..APPEND_ATTEMPTS {
        if attempt > 0 {
            tokio::time::sleep(APPEND_BACKOFF * attempt).await;
        }
        if let Ok(Ok(_)) = tokio::time::timeout(APPEND_TIMEOUT, log.append(entry)).await {
            return;
        }
    }
    *failures += 1;
    tracing::error!(
        record_seq,
        kind = entry.kind.as_str(),
        attempts = APPEND_ATTEMPTS,
        event_log_append_failures = *failures,
        "public event log append exhausted retries"
    );
}

/// Deletes expired events now and then every hour.
pub(crate) async fn retention_loop<L: EventLog>(log: L, retention_days: u32) {
    let age = time::Duration::days(i64::from(retention_days));
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(60 * 60));
    loop {
        interval.tick().await;
        match log.prune(age).await {
            Ok(0) => {}
            Ok(deleted) => tracing::info!(deleted, "pruned expired realm events"),
            Err(()) => tracing::warn!("realm event retention failed"),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
