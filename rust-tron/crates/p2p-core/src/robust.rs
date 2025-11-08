use std::time::{Duration, Instant};
use tron_types::PeerId;
use tracing::{debug, warn};

/// Timeout checker for tracking request/response timeouts
#[derive(Debug)]
pub struct TimeoutTracker {
    /// Timeout duration
    timeout: Duration,
}

impl TimeoutTracker {
    pub fn new(timeout_secs: u64) -> Self {
        Self {
            timeout: Duration::from_secs(timeout_secs),
        }
    }

    /// Check if a request has timed out
    pub fn is_timed_out(&self, request_time: Option<Instant>) -> bool {
        match request_time {
            Some(time) => time.elapsed() >= self.timeout,
            None => false,
        }
    }

    /// Get remaining time before timeout
    pub fn time_remaining(&self, request_time: Option<Instant>) -> Option<Duration> {
        match request_time {
            Some(time) => {
                let elapsed = time.elapsed();
                if elapsed < self.timeout {
                    Some(self.timeout - elapsed)
                } else {
                    None
                }
            }
            None => Some(self.timeout),
        }
    }
}

/// Retry logic with exponential backoff
#[derive(Debug)]
pub struct RetryPolicy {
    max_retries: usize,
    base_delay: Duration,
}

impl RetryPolicy {
    pub fn new(max_retries: usize, base_delay_secs: u64) -> Self {
        Self {
            max_retries,
            base_delay: Duration::from_secs(base_delay_secs),
        }
    }

    /// Check if should retry based on failure count
    pub fn should_retry(&self, failure_count: usize) -> bool {
        failure_count < self.max_retries
    }

    /// Calculate backoff delay with exponential backoff
    /// Returns: base_delay * 2^failure_count
    pub fn backoff_delay(&self, failure_count: usize) -> Duration {
        let multiplier = 2_u32.saturating_pow(failure_count as u32);
        self.base_delay.saturating_mul(multiplier)
    }

    /// Check if enough time has passed since last retry
    pub fn can_retry_now(&self, failure_count: usize, last_retry: Option<Instant>) -> bool {
        if !self.should_retry(failure_count) {
            return false;
        }

        match last_retry {
            Some(time) => {
                let backoff = self.backoff_delay(failure_count);
                time.elapsed() >= backoff
            }
            None => true, // First retry
        }
    }

    /// Log retry attempt
    pub fn log_retry(&self, peer_id: &PeerId, failure_count: usize, context: &str) {
        let backoff = self.backoff_delay(failure_count);
        warn!(
            "Retrying {} for peer {} (attempt {}/{}, backoff: {:?})",
            context,
            peer_id,
            failure_count + 1,
            self.max_retries,
            backoff
        );
    }
}

/// Rate limiter using token bucket algorithm
#[derive(Debug)]
pub struct RateLimiter {
    max_per_second: usize,
}

impl RateLimiter {
    pub fn new(max_per_second: usize) -> Self {
        Self { max_per_second }
    }

    /// Check if message should be allowed (updates counter)
    /// Returns true if allowed, false if rate limit exceeded
    pub fn allow_message(
        &self,
        current_count: &mut usize,
        window_start: &mut Option<Instant>,
    ) -> bool {
        let now = Instant::now();

        // Reset counter if new second window
        match *window_start {
            Some(start) if now.duration_since(start) >= Duration::from_secs(1) => {
                *current_count = 0;
                *window_start = Some(now);
            }
            None => {
                *window_start = Some(now);
                *current_count = 0;
            }
            _ => {}
        }

        // Check limit
        if *current_count >= self.max_per_second {
            debug!(
                "Rate limit exceeded: {}/{}",
                *current_count, self.max_per_second
            );
            return false;
        }

        *current_count += 1;
        true
    }
}

/// Backpressure controller
#[derive(Debug)]
pub struct BackpressureController {
    max_pending: usize,
}

impl BackpressureController {
    pub fn new(max_pending: usize) -> Self {
        Self { max_pending }
    }

    /// Check if can accept more messages
    pub fn can_send(&self, pending_count: usize) -> bool {
        pending_count < self.max_pending
    }

    /// Get number of slots available
    pub fn available_slots(&self, pending_count: usize) -> usize {
        self.max_pending.saturating_sub(pending_count)
    }

    /// Check if backpressure should be applied
    pub fn should_apply_backpressure(&self, pending_count: usize) -> bool {
        // Apply backpressure when 80% full
        let threshold = (self.max_pending * 80) / 100;
        pending_count >= threshold
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::sleep;

    #[test]
    fn test_timeout_tracker() {
        let tracker = TimeoutTracker::new(2);
        let start = Instant::now();

        assert!(!tracker.is_timed_out(Some(start)));
        sleep(Duration::from_secs(3));
        assert!(tracker.is_timed_out(Some(start)));
    }

    #[test]
    fn test_retry_policy() {
        let policy = RetryPolicy::new(3, 2);

        assert!(policy.should_retry(0));
        assert!(policy.should_retry(2));
        assert!(!policy.should_retry(3));

        assert_eq!(policy.backoff_delay(0), Duration::from_secs(2));
        assert_eq!(policy.backoff_delay(1), Duration::from_secs(4));
        assert_eq!(policy.backoff_delay(2), Duration::from_secs(8));
    }

    #[test]
    fn test_rate_limiter() {
        let limiter = RateLimiter::new(3);
        let mut count = 0;
        let mut window = None;

        assert!(limiter.allow_message(&mut count, &mut window));
        assert!(limiter.allow_message(&mut count, &mut window));
        assert!(limiter.allow_message(&mut count, &mut window));
        assert!(!limiter.allow_message(&mut count, &mut window)); // 4th should fail
    }

    #[test]
    fn test_backpressure_controller() {
        let controller = BackpressureController::new(100);

        assert!(controller.can_send(50));
        assert!(!controller.can_send(100));

        assert_eq!(controller.available_slots(90), 10);
        assert_eq!(controller.available_slots(100), 0);

        assert!(!controller.should_apply_backpressure(50)); // 50%
        assert!(controller.should_apply_backpressure(85)); // 85%
    }
}
