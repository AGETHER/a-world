//! Token-bucket rate limits for A-LINK (SECURITY §3: message flooding).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Default envelopes per agent per minute (across all its connections).
pub(crate) const DEFAULT_AGENT_PER_MINUTE: u32 = 30;
/// Default frames per connection per minute.
pub(crate) const DEFAULT_CONNECTION_PER_MINUTE: u32 = 120;
/// Idle agent buckets are forgotten after this long once the table grows large.
const IDLE: Duration = Duration::from_secs(120);
const PRUNE_ABOVE: usize = 10_000;

/// A bucket holding up to `per_minute` tokens, refilled evenly over a minute.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bucket {
    tokens: f64,
    last: Instant,
}

impl Bucket {
    pub(crate) fn full(per_minute: u32, now: Instant) -> Self {
        Self {
            tokens: f64::from(per_minute),
            last: now,
        }
    }

    /// Takes one token if available.
    pub(crate) fn take(&mut self, per_minute: u32, now: Instant) -> bool {
        let capacity = f64::from(per_minute);
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * capacity / 60.0).min(capacity);
        self.last = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// Per-agent buckets shared by every connection.
#[derive(Clone)]
pub(crate) struct AgentLimiter {
    per_minute: u32,
    buckets: Arc<Mutex<HashMap<String, Bucket>>>,
}

impl AgentLimiter {
    pub(crate) fn new(per_minute: u32) -> Self {
        Self {
            per_minute,
            buckets: Arc::default(),
        }
    }

    /// Takes one token for `agent`. Fails open only if the lock is poisoned.
    pub(crate) fn take(&self, agent: &str, now: Instant) -> bool {
        let Ok(mut buckets) = self.buckets.lock() else {
            return true;
        };
        if buckets.len() > PRUNE_ABOVE {
            buckets.retain(|_, bucket| now.saturating_duration_since(bucket.last) < IDLE);
        }
        buckets
            .entry(agent.to_owned())
            .or_insert_with(|| Bucket::full(self.per_minute, now))
            .take(self.per_minute, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_allows_a_burst_then_refills_over_time() {
        let t0 = Instant::now();
        let mut bucket = Bucket::full(3, t0);
        assert!(bucket.take(3, t0));
        assert!(bucket.take(3, t0));
        assert!(bucket.take(3, t0));
        assert!(!bucket.take(3, t0));
        // 3 per minute = one token every 20 s.
        assert!(!bucket.take(3, t0 + Duration::from_secs(19)));
        assert!(bucket.take(3, t0 + Duration::from_secs(21)));
    }

    #[test]
    fn agents_have_separate_buckets() {
        let limiter = AgentLimiter::new(1);
        let now = Instant::now();
        assert!(limiter.take("ada", now));
        assert!(!limiter.take("ada", now));
        assert!(limiter.take("mira", now));
    }
}
