//! In-process token-bucket rate limiting.
//!
//! The backend runs as a single instance on the free-tier host, so an in-memory
//! limiter is authoritative. If the service is ever scaled horizontally this must
//! move to a shared store (e.g. Redis or Postgres advisory buckets); that boundary
//! is documented in `docs/operations.md`.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

#[derive(Debug, Clone, Copy)]
pub struct Policy {
    /// Burst capacity.
    pub capacity: f64,
    /// Sustained rate per minute.
    pub per_minute: f64,
}

pub const GLOBAL: Policy = Policy {
    capacity: 60.0,
    per_minute: 300.0,
};
pub const AUTH: Policy = Policy {
    capacity: 5.0,
    per_minute: 20.0,
};
pub const UPTIME: Policy = Policy {
    capacity: 3.0,
    per_minute: 10.0,
};

struct Bucket {
    tokens: f64,
    updated: Instant,
}

pub struct RateLimiter {
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Returns true when the request is allowed under `policy`.
    pub fn check(&self, key: &str, policy: Policy) -> bool {
        let mut map = self.buckets.lock().expect("rate limiter mutex poisoned");
        // Opportunistic cleanup keeps the map bounded under key churn.
        if map.len() > 20_000 {
            let cutoff = Instant::now() - std::time::Duration::from_secs(600);
            map.retain(|_, b| b.updated > cutoff);
        }
        let now = Instant::now();
        let bucket = map.entry(key.to_string()).or_insert(Bucket {
            tokens: policy.capacity,
            updated: now,
        });
        let elapsed = now.duration_since(bucket.updated).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * policy.per_minute / 60.0).min(policy.capacity);
        bucket.updated = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_allows_burst_then_denies() {
        let limiter = RateLimiter::new();
        let policy = Policy {
            capacity: 3.0,
            per_minute: 60.0,
        };
        assert!(limiter.check("ip", policy));
        assert!(limiter.check("ip", policy));
        assert!(limiter.check("ip", policy));
        assert!(!limiter.check("ip", policy));
        // A different key has its own budget.
        assert!(limiter.check("other", policy));
    }
}
