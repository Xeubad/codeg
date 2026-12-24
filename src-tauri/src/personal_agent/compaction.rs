//! The personal agent's compaction rules: the pre-delivery decision, and the
//! streaks that pause auto-compaction on a session it cannot shrink.
//!
//! The reading, the threshold test and the command come from the kanban's
//! `work_task::compact` — the same feature, applied before every delivery
//! instead of before a resumed task round.

use serde::{Deserialize, Serialize};

use crate::work_task::compact;

/// What to do before a delivery.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PreDelivery {
    /// Send the compact command first. `forced` after a context overflow:
    /// then the reading and the pause do not count.
    Compact { forced: bool },
    /// Deliver right away, for this reason (shown on the status panel).
    Deliver(&'static str),
}

/// How long one automatic compaction attempt silences the next, per segment:
/// counted from when the attempt settles, whether it started or failed to
/// send. It never holds a delivery back.
pub const AUTO_COMPACT_COOLDOWN: chrono::Duration = chrono::Duration::seconds(120);

/// Decide whether the next delivery compacts first.
///
/// `skip_once` is set right after any compaction attempt — successful,
/// failed, refused or canceled — so the batch that was waiting for it goes
/// out next: a failed compaction must not hold the owner's message back
/// behind another attempt.
///
/// `cooldown` is an automatic attempt that just settled: no second automatic
/// one until it ends. `stale` is a frame whose `(epoch, seq)` was already
/// consumed by the last automatic compaction attempt: even after cooldown ends,
/// auto-compaction waits for a newer `UsageUpdate` frame. A forced one (an
/// overflow) and the owner's go through.
pub fn decide(
    forced: bool,
    threshold: i32,
    paused: bool,
    skip_once: bool,
    cooldown: bool,
    stale: bool,
    percent: Option<f64>,
) -> PreDelivery {
    if skip_once {
        return PreDelivery::Deliver("skipped_after_attempt");
    }
    if forced {
        return PreDelivery::Compact { forced: true };
    }
    if threshold <= 0 {
        return PreDelivery::Deliver("disabled");
    }
    if paused {
        return PreDelivery::Deliver("paused");
    }
    if cooldown {
        return PreDelivery::Deliver("cooldown");
    }
    if stale {
        return PreDelivery::Deliver("stale_frame");
    }
    match percent {
        None => PreDelivery::Deliver("usage_unknown"),
        Some(p) if compact::trips_threshold(p, threshold) => PreDelivery::Compact { forced: false },
        Some(_) => PreDelivery::Deliver("below"),
    }
}

/// Whether `current` is the same or an older frame on the same stream as the
/// sample already consumed by the last automatic compaction attempt.
pub fn is_stale_for_auto(last_auto: Option<UsageSample>, current: Option<UsageSample>) -> bool {
    match (last_auto, current) {
        (Some(prev), Some(now)) => now.epoch == prev.epoch && now.seq <= prev.seq,
        _ => false,
    }
}

/// One live usage sample, by the frame that carried it. Its numbers say how
/// full the window was; its `epoch`/`seq` say *which* frame — the only way to
/// tell a newer sample from an older one, since two frames may carry
/// identical `used`/`size`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UsageSample {
    /// The stream this sample came from (process instance, connection,
    /// native session). A persisted epoch never matches a new process's.
    pub epoch: u64,
    /// Position in that stream; only `UsageUpdate` frames advance it.
    pub seq: u64,
    /// The window the frame reported. A different one is not comparable.
    pub size: u64,
}

/// A baseline written before samples carried an identity (`[used, size]`)
/// reads as epoch 0 — a stream no build ever issues — so it compares with
/// nothing and its judgement is skipped, not guessed.
impl<'de> Deserialize<'de> for UsageSample {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Sample {
                epoch: u64,
                seq: u64,
                size: u64,
            },
            Legacy([u64; 2]),
        }
        Ok(match Repr::deserialize(deserializer)? {
            Repr::Sample { epoch, seq, size } => UsageSample { epoch, seq, size },
            Repr::Legacy([_, size]) => UsageSample {
                epoch: 0,
                seq: 0,
                size,
            },
        })
    }
}

/// What judging the last auto-compaction came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judge {
    /// No compaction is waiting to be judged.
    Idle,
    /// Judged. `trips` — the reading was still at or above the threshold;
    /// `pause` — that was one too many in a row.
    Judged { trips: bool, pause: bool },
    /// Not comparable; the judgement waits for a later turn. Carries the
    /// reason for the diagnostics log.
    Skipped(&'static str),
}

/// Compactions in a row that did not help, per segment. Persisted with the
/// segment, so a restart does not reset the count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Streaks {
    /// Auto-compactions in a row whose next normal turn still read at or
    /// above the threshold.
    #[serde(default)]
    pub ineffective: u32,
    /// Auto-compactions in a row that failed, were refused or were canceled.
    #[serde(default)]
    pub failures: u32,
    /// The last auto-compaction succeeded; judge it at the end of the next
    /// normal turn that yields a comparable sample.
    #[serde(default)]
    pub judge_next_turn: bool,
    /// The sample the compaction settled on. The next turn compares by its
    /// epoch and seq — not by its numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judge_settled: Option<UsageSample>,
    /// The usage sample already consumed by the last automatic compaction
    /// attempt. Prevents re-triggering on the exact same stale frame after
    /// cooldown expires when no new `UsageUpdate` frame has arrived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_auto_sample: Option<UsageSample>,
}

/// How many unhelpful compactions in a row pause auto-compaction.
pub const PAUSE_AFTER: u32 = 2;

impl Streaks {
    /// Record how an auto-compaction ended, and the sample it settled on
    /// (`None` when no live reading is known). Returns whether to pause.
    pub fn after_compaction(&mut self, succeeded: bool, settled: Option<UsageSample>) -> bool {
        if settled.is_some() {
            self.last_auto_sample = settled;
        }
        if succeeded {
            self.failures = 0;
            self.judge_next_turn = true;
            self.judge_settled = settled;
            false
        } else {
            self.failures += 1;
            self.judge_next_turn = false;
            self.judge_settled = None;
            self.failures >= PAUSE_AFTER
        }
    }

    /// Judge the last auto-compaction by the reading at the end of the first
    /// normal turn after it.
    ///
    /// Only a *later frame of the same sample stream* is comparable: same
    /// epoch, seq past the settled one, and the same window. A missing
    /// reading, a missing frame, no settled baseline, a different stream
    /// (reconnect, restart, another native session) or a changed window all
    /// skip — and skipping never pauses, it waits for a comparable turn.
    pub fn after_turn(
        &mut self,
        threshold: i32,
        percent: Option<f64>,
        sample: Option<UsageSample>,
    ) -> Judge {
        if !self.judge_next_turn {
            return Judge::Idle;
        }
        let Some(p) = percent else {
            return Judge::Skipped("usage_unknown");
        };
        let Some(settled) = self.judge_settled else {
            return Judge::Skipped("no_baseline");
        };
        let Some(now) = sample else {
            return Judge::Skipped("no_frame");
        };
        if now.epoch != settled.epoch {
            return Judge::Skipped("session_changed");
        }
        if now.seq <= settled.seq {
            return Judge::Skipped("stale_frame");
        }
        if now.size != settled.size {
            return Judge::Skipped("size_changed");
        }
        self.judge_next_turn = false;
        self.judge_settled = None;
        if compact::trips_threshold(p, threshold) {
            self.ineffective += 1;
            Judge::Judged {
                trips: true,
                pause: self.ineffective >= PAUSE_AFTER,
            }
        } else {
            self.ineffective = 0;
            Judge::Judged {
                trips: false,
                pause: false,
            }
        }
    }

    /// A pause was lifted (by the owner, or a new segment): start over.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Whether an agent error reads as "the context is full". The adapters word
/// it differently, so this is a list of the phrasings seen in the wild; a miss
/// leaves the turn treated as an ordinary failure.
pub fn looks_like_context_overflow(message: &str, code: Option<&str>) -> bool {
    if matches!(code, Some("context_length_exceeded" | "context_overflow")) {
        return true;
    }
    let m = message.to_ascii_lowercase();
    [
        "prompt is too long",
        "context length",
        "context_length_exceeded",
        "maximum context",
        "context window",
        "too many tokens",
        "exceeds the context",
        "input is too long",
        "token limit",
    ]
    .iter()
    .any(|needle| m.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_decision_follows_the_kanban_threshold() {
        assert_eq!(
            decide(false, 70, false, false, false, false, Some(70.0)),
            PreDelivery::Compact { forced: false }
        );
        assert_eq!(
            decide(false, 70, false, false, false, false, Some(69.9)),
            PreDelivery::Deliver("below")
        );
        assert_eq!(
            decide(false, 0, false, false, false, false, Some(99.0)),
            PreDelivery::Deliver("disabled")
        );
        assert_eq!(
            decide(false, 70, true, false, false, false, Some(99.0)),
            PreDelivery::Deliver("paused")
        );
        assert_eq!(
            decide(false, 70, false, false, false, false, None),
            PreDelivery::Deliver("usage_unknown")
        );
    }

    #[test]
    fn an_overflow_forces_one_compaction_past_the_pause() {
        assert_eq!(
            decide(true, 0, true, false, false, false, None),
            PreDelivery::Compact { forced: true }
        );
        // A forced one goes past the cooldown and stale-frame guard too.
        assert_eq!(
            decide(true, 70, false, false, true, true, Some(99.0)),
            PreDelivery::Compact { forced: true }
        );
        // …but never twice in a row: the batch waiting for it goes out next.
        assert_eq!(
            decide(true, 70, false, true, false, false, Some(99.0)),
            PreDelivery::Deliver("skipped_after_attempt")
        );
    }

    #[test]
    fn one_automatic_attempt_silences_the_next_until_the_cooldown_ends() {
        assert_eq!(
            decide(false, 70, false, false, true, false, Some(99.0)),
            PreDelivery::Deliver("cooldown")
        );
        // Off is off: the cooldown has nothing to silence.
        assert_eq!(
            decide(false, 0, false, false, true, false, Some(99.0)),
            PreDelivery::Deliver("disabled")
        );
        assert_eq!(
            decide(false, 70, false, false, true, false, Some(69.0)),
            PreDelivery::Deliver("cooldown")
        );
    }

    #[test]
    fn a_stale_frame_blocks_auto_compaction_after_cooldown_until_newer_seq_arrives() {
        let mut s = Streaks::default();
        let consumed = sample(1, 5, 100_000);
        assert!(!s.after_compaction(true, Some(consumed)));
        assert_eq!(s.last_auto_sample, Some(consumed));

        // Same frame or older seq on the same epoch is stale even once cooldown expires.
        assert!(is_stale_for_auto(s.last_auto_sample, Some(sample(1, 5, 100_000))));
        assert!(is_stale_for_auto(s.last_auto_sample, Some(sample(1, 4, 100_000))));
        assert_eq!(
            decide(
                false,
                70,
                false,
                false,
                false,
                is_stale_for_auto(s.last_auto_sample, Some(sample(1, 5, 100_000))),
                Some(90.0),
            ),
            PreDelivery::Deliver("stale_frame")
        );

        // Newer seq with equal size can evaluate once cooldown allows.
        let newer = sample(1, 6, 100_000);
        assert!(!is_stale_for_auto(s.last_auto_sample, Some(newer)));
        assert_eq!(
            decide(
                false,
                70,
                false,
                false,
                false,
                is_stale_for_auto(s.last_auto_sample, Some(newer)),
                Some(90.0),
            ),
            PreDelivery::Compact { forced: false }
        );

        // Cross-connection (epoch change) is a fresh stream, not stale.
        let new_epoch = sample(2, 1, 100_000);
        assert!(!is_stale_for_auto(s.last_auto_sample, Some(new_epoch)));

        // Forced overflow still bypasses stale-frame skip.
        assert_eq!(
            decide(true, 70, false, false, false, true, Some(90.0)),
            PreDelivery::Compact { forced: true }
        );
    }

    #[test]
    fn legacy_persisted_streaks_without_last_auto_sample_parse_cleanly() {
        let s: Streaks = serde_json::from_str(
            r#"{"ineffective":2,"failures":0,"judge_next_turn":false}"#,
        )
        .unwrap();
        assert_eq!(s.ineffective, 2);
        assert_eq!(s.failures, 0);
        assert!(!s.judge_next_turn);
        assert_eq!(s.judge_settled, None);
        assert_eq!(s.last_auto_sample, None);
        assert!(!is_stale_for_auto(s.last_auto_sample, Some(sample(1, 1, 100_000))));
    }

    #[test]
    fn two_failures_in_a_row_pause() {
        let mut s = Streaks::default();
        assert!(!s.after_compaction(false, None));
        assert!(s.after_compaction(false, None));
        // A success in between resets the count.
        let mut s = Streaks::default();
        assert!(!s.after_compaction(false, None));
        assert!(!s.after_compaction(true, None));
        assert!(!s.after_compaction(false, None));
    }

    fn sample(epoch: u64, seq: u64, size: u64) -> UsageSample {
        UsageSample { epoch, seq, size }
    }

    #[test]
    fn two_ineffective_compactions_in_a_row_pause() {
        let mut s = Streaks::default();
        s.after_compaction(true, Some(sample(7, 10, 200_000)));
        assert_eq!(
            s.after_turn(70, Some(80.0), Some(sample(7, 11, 200_000))),
            Judge::Judged {
                trips: true,
                pause: false
            }
        );
        // Only the first judged normal turn after a compaction counts.
        assert_eq!(
            s.after_turn(70, Some(95.0), Some(sample(7, 12, 200_000))),
            Judge::Idle
        );
        s.after_compaction(true, Some(sample(7, 12, 200_000)));
        assert_eq!(
            s.after_turn(70, Some(75.0), Some(sample(7, 13, 200_000))),
            Judge::Judged {
                trips: true,
                pause: true
            }
        );
        // One that worked resets the count.
        let mut s = Streaks::default();
        s.after_compaction(true, Some(sample(7, 10, 200_000)));
        assert_eq!(
            s.after_turn(70, Some(80.0), Some(sample(7, 11, 200_000))),
            Judge::Judged {
                trips: true,
                pause: false
            }
        );
        s.after_compaction(true, Some(sample(7, 11, 200_000)));
        assert_eq!(
            s.after_turn(70, Some(30.0), Some(sample(7, 12, 200_000))),
            Judge::Judged {
                trips: false,
                pause: false
            }
        );
        assert_eq!(s.ineffective, 0);
    }

    #[test]
    fn a_newer_frame_judges_even_when_its_numbers_repeat() {
        // The acceptance case: a real new frame may carry identical numbers.
        let mut s = Streaks::default();
        s.after_compaction(true, Some(sample(7, 10, 200_000)));
        assert_eq!(
            s.after_turn(70, Some(90.0), Some(sample(7, 11, 200_000))),
            Judge::Judged {
                trips: true,
                pause: false
            }
        );
        assert!(!s.judge_next_turn);
        assert_eq!(s.ineffective, 1);
    }

    #[test]
    fn an_old_or_missing_frame_skips_and_waits() {
        let mut s = Streaks::default();
        s.after_compaction(true, Some(sample(7, 10, 200_000)));
        // No newer usage_update: the settled frame is all there is.
        assert_eq!(
            s.after_turn(70, Some(90.0), Some(sample(7, 10, 200_000))),
            Judge::Skipped("stale_frame")
        );
        // An older frame is no better.
        assert_eq!(
            s.after_turn(70, Some(90.0), Some(sample(7, 3, 200_000))),
            Judge::Skipped("stale_frame")
        );
        // No frame at all — a transcript reading — waits.
        assert_eq!(
            s.after_turn(70, Some(90.0), None),
            Judge::Skipped("no_frame")
        );
        // An unknown percentage waits too.
        assert_eq!(
            s.after_turn(70, None, Some(sample(7, 11, 200_000))),
            Judge::Skipped("usage_unknown")
        );
        // Nothing was counted and nothing paused; a comparable turn judges.
        assert!(s.judge_next_turn);
        assert_eq!(s.ineffective, 0);
        assert_eq!(
            s.after_turn(70, Some(90.0), Some(sample(7, 12, 200_000))),
            Judge::Judged {
                trips: true,
                pause: false
            }
        );
    }

    #[test]
    fn a_changed_window_or_stream_skips_and_waits() {
        // A percentage of another window is not comparable.
        let mut s = Streaks::default();
        s.after_compaction(true, Some(sample(7, 10, 200_000)));
        assert_eq!(
            s.after_turn(70, Some(90.0), Some(sample(7, 11, 100_000))),
            Judge::Skipped("size_changed")
        );
        // Another connection or native session is another stream.
        assert_eq!(
            s.after_turn(70, Some(90.0), Some(sample(8, 11, 200_000))),
            Judge::Skipped("session_changed")
        );
        assert!(s.judge_next_turn);
        assert_eq!(s.ineffective, 0);
    }

    #[test]
    fn a_compaction_without_a_baseline_is_never_judged() {
        let mut s = Streaks::default();
        s.after_compaction(true, None);
        assert_eq!(
            s.after_turn(70, Some(90.0), Some(sample(7, 11, 200_000))),
            Judge::Skipped("no_baseline")
        );
        assert!(s.judge_next_turn);
        assert_eq!(s.ineffective, 0);
    }

    #[test]
    fn a_pre_seq_baseline_reads_as_a_stream_that_never_matches() {
        // Written by an older build as `[used, size]`: parses, but epoch 0
        // compares with nothing, so the judgement waits for a live sample.
        let s: Streaks =
            serde_json::from_str(r#"{"judge_next_turn":true,"judge_settled":[180000,200000]}"#)
                .unwrap();
        assert_eq!(s.judge_settled, Some(sample(0, 0, 200_000)));
        let mut s = s;
        assert_eq!(
            s.after_turn(70, Some(90.0), Some(sample(7, 11, 200_000))),
            Judge::Skipped("session_changed")
        );
    }

    #[test]
    fn overflow_errors_are_recognized() {
        assert!(looks_like_context_overflow("Prompt is too long: 210000 tokens", None));
        assert!(looks_like_context_overflow("x", Some("context_length_exceeded")));
        assert!(looks_like_context_overflow(
            "This model's maximum context length is 128000 tokens",
            None
        ));
        assert!(!looks_like_context_overflow("rate limited", None));
    }
}
