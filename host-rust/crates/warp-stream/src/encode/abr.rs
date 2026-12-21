//! AIMD Adaptive Bitrate (ABR) controller adjusting encoder target bitrate every 200ms from client telemetry.

use warp_proto::input::TelemetryFeedback;

/// Configuration bounds for [`AimdAbrController`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbrConfig {
    pub min_bitrate_kbps: u32,
    pub max_bitrate_kbps: u32,
    pub additive_step_kbps: u32,
    pub multiplicative_decrease_pct: u32,
    pub max_healthy_decode_queue: u16,
    pub high_rtt_threshold_us: u32,
}

impl Default for AbrConfig {
    fn default() -> Self {
        Self {
            min_bitrate_kbps: 6_000,
            max_bitrate_kbps: 50_000,
            additive_step_kbps: 1_000,
            multiplicative_decrease_pct: 20,
            max_healthy_decode_queue: 2,
            high_rtt_threshold_us: 35_000,
        }
    }
}

/// Additive-Increase / Multiplicative-Decrease (AIMD) bitrate controller (`docs/PLAN.md §2.2 & §4.3`).
#[derive(Debug, Clone)]
pub struct AimdAbrController {
    config: AbrConfig,
    current_bitrate_kbps: u32,
    clean_streak: u32,
}

impl AimdAbrController {
    #[must_use]
    pub fn new(initial_bitrate_kbps: u32, mut config: AbrConfig) -> Self {
        if config.min_bitrate_kbps > config.max_bitrate_kbps {
            std::mem::swap(&mut config.min_bitrate_kbps, &mut config.max_bitrate_kbps);
        }
        let clamped = initial_bitrate_kbps.clamp(config.min_bitrate_kbps, config.max_bitrate_kbps);
        Self {
            config,
            current_bitrate_kbps: clamped,
            clean_streak: 0,
        }
    }

    #[must_use]
    pub const fn current_bitrate_kbps(&self) -> u32 {
        self.current_bitrate_kbps
    }

    /// Processes a 200ms [`TelemetryFeedback`] report and returns `Some(new_bitrate_kbps)` if target changed.
    pub fn on_feedback(&mut self, fb: &TelemetryFeedback) -> Option<u32> {
        let congested = fb.unrecovered_frames > 0
            || fb.decode_queue_depth > self.config.max_healthy_decode_queue
            || fb.rtt_us > self.config.high_rtt_threshold_us;

        let prev = self.current_bitrate_kbps;
        if congested {
            self.clean_streak = 0;
            let drop_factor =
                100u32.saturating_sub(self.config.multiplicative_decrease_pct.min(50));
            let next = (u64::from(prev) * u64::from(drop_factor) / 100) as u32;
            self.current_bitrate_kbps =
                next.clamp(self.config.min_bitrate_kbps, self.config.max_bitrate_kbps);
        } else if fb.fec_recovered_shards > 4 {
            // Mild loss absorbed by FEC: hold steady without ramping up.
            self.clean_streak = 0;
        } else {
            self.clean_streak += 1;
            if self.clean_streak >= 3 {
                self.clean_streak = 0;
                let next = prev.saturating_add(self.config.additive_step_kbps);
                self.current_bitrate_kbps =
                    next.clamp(self.config.min_bitrate_kbps, self.config.max_bitrate_kbps);
            }
        }

        if self.current_bitrate_kbps != prev {
            Some(self.current_bitrate_kbps)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aimd_decreases_multiplicatively_on_loss_and_increases_additively_when_clean() {
        let mut abr = AimdAbrController::new(30_000, AbrConfig::default());
        let loss_fb = TelemetryFeedback {
            interval_ms: 200,
            fec_recovered_shards: 6,
            unrecovered_frames: 1,
            decode_queue_depth: 1,
            avg_decode_time_us: 2000,
            rtt_us: 5000,
            rx_bitrate_kbps: 28_000,
        };
        assert_eq!(abr.on_feedback(&loss_fb), Some(24_000));

        let clean_fb = TelemetryFeedback {
            interval_ms: 200,
            fec_recovered_shards: 0,
            unrecovered_frames: 0,
            decode_queue_depth: 1,
            avg_decode_time_us: 2000,
            rtt_us: 4000,
            rx_bitrate_kbps: 24_000,
        };
        assert_eq!(abr.on_feedback(&clean_fb), None);
        assert_eq!(abr.on_feedback(&clean_fb), None);
        assert_eq!(abr.on_feedback(&clean_fb), Some(25_000));
    }
}
