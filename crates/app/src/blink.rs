//! When a blinking cursor is on and when to look again.
//!
//! The cursor is on for a while after every key press or burst of output (so it
//! never disappears while you type), then follows a steady on/off rhythm.

use std::time::Duration;

/// How long the cursor stays on, then off, in each phase.
pub const PHASE_MS: u64 = 530;

/// Whether the cursor shows `since_activity` after the last key or output.
pub fn visible(blink: bool, since_activity: Duration) -> bool {
    !blink || (since_activity.as_millis() as u64 / PHASE_MS).is_multiple_of(2)
}

/// How long from now until the cursor next changes.
pub fn until_next_change(since_activity: Duration) -> Duration {
    let elapsed = since_activity.as_millis() as u64;
    Duration::from_millis(PHASE_MS - elapsed % PHASE_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_cursor_that_does_not_blink_is_always_visible() {
        for t in [0, 529, 530, 1060, 99_999] {
            assert!(visible(false, ms(t)), "{t}");
        }
    }

    #[test]
    fn a_blinking_cursor_is_on_right_after_activity_then_alternates() {
        assert!(visible(true, ms(0)));
        assert!(visible(true, ms(PHASE_MS - 1)));
        assert!(!visible(true, ms(PHASE_MS)));
        assert!(!visible(true, ms(2 * PHASE_MS - 1)));
        assert!(visible(true, ms(2 * PHASE_MS)));
    }

    #[test]
    fn the_next_change_is_at_the_next_phase_boundary() {
        assert_eq!(until_next_change(ms(0)), ms(PHASE_MS));
        assert_eq!(until_next_change(ms(100)), ms(PHASE_MS - 100));
        assert_eq!(until_next_change(ms(PHASE_MS)), ms(PHASE_MS));
        assert_eq!(until_next_change(ms(PHASE_MS + 30)), ms(PHASE_MS - 30));
    }
}
