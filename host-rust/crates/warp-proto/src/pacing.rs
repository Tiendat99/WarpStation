//! Adaptive UDP micro-pacing (0ms on small frames `<= 6` packets; `0.5-1.5ms` window on large frames)
//! and audio-first prioritized transmit queue.

use std::collections::VecDeque;
use std::time::Duration;

/// Configuration for [`AdaptivePacer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdaptivePacerConfig {
    /// Frames with `<= small_frame_threshold` MTU packets transmit immediately with 0ms pacing delay.
    pub small_frame_threshold: usize,
    /// Minimum pacing window (microseconds) for frames just above `small_frame_threshold`.
    pub min_window_us: u64,
    /// Maximum pacing window (microseconds) for large I-frames.
    pub max_window_us: u64,
    /// Packet count at which the pacing window reaches `max_window_us`.
    pub saturation_packets: usize,
}

impl Default for AdaptivePacerConfig {
    fn default() -> Self {
        Self {
            small_frame_threshold: 6,
            min_window_us: 500,
            max_window_us: 1500,
            saturation_packets: 32,
        }
    }
}

/// Computes per-packet send delay offsets to avoid Wi-Fi router bufferbloat without delaying small P-frames.
#[derive(Debug, Clone, Copy)]
pub struct AdaptivePacer {
    config: AdaptivePacerConfig,
}

impl Default for AdaptivePacer {
    fn default() -> Self {
        Self::new(AdaptivePacerConfig::default())
    }
}

impl AdaptivePacer {
    #[must_use]
    pub const fn new(config: AdaptivePacerConfig) -> Self {
        Self { config }
    }

    /// Computes total pacing window duration for a frame made of `packet_count` packets.
    #[must_use]
    pub fn window_for_packet_count(&self, packet_count: usize) -> Duration {
        if packet_count <= self.config.small_frame_threshold {
            return Duration::ZERO;
        }
        let sat = self
            .config
            .saturation_packets
            .max(self.config.small_frame_threshold + 1);
        let span = sat - self.config.small_frame_threshold;
        let excess = (packet_count - self.config.small_frame_threshold).min(span);
        let window_range = self
            .config
            .max_window_us
            .saturating_sub(self.config.min_window_us);
        let us = self
            .config
            .min_window_us
            .saturating_add(window_range.saturating_mul(excess as u64) / span as u64);
        Duration::from_micros(us)
    }

    /// Returns monotonic send offset durations from frame start (`0..packet_count`).
    ///
    /// Small frames (`<= 6` packets) receive `[Duration::ZERO; packet_count]` (`0ms` pacing overhead).
    #[must_use]
    pub fn compute_offsets(&self, packet_count: usize) -> Vec<Duration> {
        if packet_count == 0 {
            return Vec::new();
        }
        let window = self.window_for_packet_count(packet_count);
        if window.is_zero() || packet_count == 1 {
            return vec![Duration::ZERO; packet_count];
        }
        let total_us = window.as_micros() as u64;
        let denom = (packet_count - 1) as u64;
        (0..packet_count)
            .map(|idx| Duration::from_micros(total_us.saturating_mul(idx as u64) / denom))
            .collect()
    }
}

/// Priority class for outgoing Host -> Client UDP packets (Audio always preempts Video).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaPriority {
    Audio,
    Pointer,
    Video,
}

/// Outgoing datagram queue guaranteeing Audio packets dequeue ahead of Pointer and Video packets.
#[derive(Debug, Default)]
pub struct PrioritizedMediaQueue {
    audio: VecDeque<Vec<u8>>,
    pointer: VecDeque<Vec<u8>>,
    video: VecDeque<Vec<u8>>,
}

impl PrioritizedMediaQueue {
    pub fn push(&mut self, priority: MediaPriority, datagram: Vec<u8>) {
        match priority {
            MediaPriority::Audio => self.audio.push_back(datagram),
            MediaPriority::Pointer => self.pointer.push_back(datagram),
            MediaPriority::Video => self.video.push_back(datagram),
        }
    }

    #[must_use]
    pub fn pop_next(&mut self) -> Option<(MediaPriority, Vec<u8>)> {
        if let Some(pkt) = self.audio.pop_front() {
            return Some((MediaPriority::Audio, pkt));
        }
        if let Some(pkt) = self.pointer.pop_front() {
            return Some((MediaPriority::Pointer, pkt));
        }
        self.video
            .pop_front()
            .map(|pkt| (MediaPriority::Video, pkt))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.audio.len() + self.pointer.len() + self.video.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
