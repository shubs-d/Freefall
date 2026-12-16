//! Session budget and action-rate limiter enforced outside the model (Section 4.3 & Section 6).

use crate::config::BudgetConfig;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetViolation {
    MaxSteps { limit: u32 },
    MaxWallTime { limit_secs: u64 },
    MaxSpendUsd { limit_cents_milli: u64 },
}

impl std::fmt::Display for BudgetViolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MaxSteps { limit } => write!(f, "max_steps ({limit}) exceeded"),
            Self::MaxWallTime { limit_secs } => {
                write!(f, "max_wall_secs ({limit_secs}s) exceeded")
            }
            Self::MaxSpendUsd { limit_cents_milli } => {
                write!(
                    f,
                    "max_spend_usd (${:.3}) exceeded",
                    *limit_cents_milli as f64 / 1000.0
                )
            }
        }
    }
}

#[derive(Debug)]
pub struct SessionBudgetTracker {
    cfg: BudgetConfig,
    started_at: Instant,
    steps_used: u32,
    spend_usd: f64,
    last_action_at: Option<Instant>,
}

impl SessionBudgetTracker {
    pub fn new(cfg: BudgetConfig, now: Instant) -> Self {
        Self {
            cfg,
            started_at: now,
            steps_used: 0,
            spend_usd: 0.0,
            last_action_at: None,
        }
    }

    pub fn record_step_and_spend(&mut self, add_spend_usd: f64) {
        self.steps_used = self.steps_used.saturating_add(1);
        self.spend_usd += add_spend_usd.max(0.0);
    }

    pub fn spend_usd(&self) -> f64 {
        self.spend_usd
    }

    pub fn steps_used(&self) -> u32 {
        self.steps_used
    }

    pub fn check(&self, now: Instant) -> Result<(), BudgetViolation> {
        if self.steps_used >= self.cfg.max_steps {
            return Err(BudgetViolation::MaxSteps {
                limit: self.cfg.max_steps,
            });
        }
        if now.saturating_duration_since(self.started_at).as_secs() >= self.cfg.max_wall_secs {
            return Err(BudgetViolation::MaxWallTime {
                limit_secs: self.cfg.max_wall_secs,
            });
        }
        if self.spend_usd > self.cfg.max_spend_usd {
            return Err(BudgetViolation::MaxSpendUsd {
                limit_cents_milli: (self.cfg.max_spend_usd * 1000.0).round() as u64,
            });
        }
        Ok(())
    }

    /// Compute any required cooldown delay before executing the next action so
    /// action rate never exceeds `cfg.max_actions_per_sec`.
    pub fn mark_action_and_delay(&mut self, now: Instant) -> Duration {
        let rate = self.cfg.max_actions_per_sec.max(0.2);
        let min_gap = Duration::from_secs_f32(1.0 / rate);
        let wait = match self.last_action_at {
            Some(prev) => {
                let elapsed = now.saturating_duration_since(prev);
                min_gap.saturating_sub(elapsed)
            }
            None => Duration::ZERO,
        };
        self.last_action_at = Some(now + wait);
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_step_wall_spend_and_rate_limits() {
        let t0 = Instant::now();
        let mut tracker = SessionBudgetTracker::new(
            BudgetConfig {
                max_steps: 2,
                max_wall_secs: 10,
                max_spend_usd: 0.05,
                max_actions_per_sec: 4.0,
            },
            t0,
        );
        assert!(tracker.check(t0).is_ok());
        assert_eq!(tracker.mark_action_and_delay(t0), Duration::ZERO);
        let delay = tracker.mark_action_and_delay(t0 + Duration::from_millis(50));
        assert!(delay >= Duration::from_millis(190));

        tracker.record_step_and_spend(0.06);
        assert!(matches!(
            tracker.check(t0 + Duration::from_secs(1)),
            Err(BudgetViolation::MaxSpendUsd { .. })
        ));
    }
}
