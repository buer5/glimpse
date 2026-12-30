//! When Glimpse speaks up after a look at the screen. What would be too late in a few minutes is said at once; the rest is
//! put aside until the user comes back to the computer. What goes unopened makes it speak less often, and one opened tip
//! brings it back.

use crate::engine::scan_guard::same_point;
use crate::storage::config::TipPace;
use crate::storage::tips::{answer, Said, CHAT};

const MINUTE: i64 = 60;
const HOUR: i64 = 3600;
/// What was waved away does not come up again for this long.
pub const LESS_SECS: i64 = 3 * 24 * HOUR;
const LONGEST_CHAT_GAP: i64 = 4 * HOUR;
/// Small talk stays this far away from anything else said at the orb.
const CHAT_CLEAR_OF_TIPS: i64 = 15 * MINUTE;
/// Away this long, the user comes back to a fresh start: the moment for what was put aside.
pub const BREAK_MS: u64 = 5 * 60 * 1000;

fn long_enough(last: Option<i64>, now: i64, gap: i64) -> bool {
    last.is_none_or(|at| now - at >= gap)
}

/// Whether a tip shows at the orb now, instead of being put aside. `last` is when a tip last showed, `passed` how many in a
/// row went unopened.
pub fn aloud(pace: TipPace, urgent: bool, passed: u32, last: Option<i64>, now: i64) -> bool {
    let gap = match (pace, urgent) {
        // Urgent ones give way too, in case the model calls everything urgent.
        (TipPace::Few, true) => (10 * MINUTE) << (passed / 2).min(2),
        (TipPace::Balanced, true) => (5 * MINUTE) << (passed / 2).min(2),
        (TipPace::More, true) => 2 * MINUTE,
        (TipPace::More, false) => (10 * MINUTE) << passed.min(3),
        (_, false) => return false,
    };
    long_enough(last, now, gap)
}

/// Whether what was put aside is brought up, now that the user is back.
pub fn brings_up(pace: TipPace, passed: u32, last: Option<i64>, now: i64) -> bool {
    pace != TipPace::Few && long_enough(last, now, (20 * MINUTE) << passed.min(3))
}

/// How far apart small talk is: the user's setting while it is welcome, further and further while nobody answers.
pub fn chat_gap(per_hour: u32, passed: u32) -> i64 {
    ((HOUR / i64::from(per_hour.max(1))) << (passed / 2).min(6)).min(LONGEST_CHAT_GAP)
}

/// Whether small talk is in place at all: nothing was said a moment ago, and none was waved away today.
pub fn chat_welcome(said: &[Said], last_tip: Option<i64>, now: i64) -> bool {
    let waved_away = said.iter().any(|s| s.kind == CHAT && s.answer.as_deref() == Some(answer::LESS) && now - s.at < 12 * HOUR);
    !waved_away && long_enough(last_tip, now, CHAT_CLEAR_OF_TIPS)
}

/// The point was made before: it waits longer when it was waved away, and less when it is urgent.
pub fn already_said(hook: &str, urgent: bool, said: &[Said], now: i64) -> bool {
    said.iter().any(|s| {
        let keeps = match s.answer.as_deref() {
            Some(answer::LESS) => LESS_SECS,
            _ if urgent => 45 * MINUTE,
            _ => 6 * HOUR,
        };
        now - s.at < keeps && same_point(hook, &s.hook)
    })
}

/// What the model is told of the day so far, so that it goes on from there.
pub fn said_today(said: &[Said]) -> String {
    const MOST: usize = 8;
    said.iter()
        .filter(|s| s.kind != CHAT)
        .take(MOST)
        .map(|s| {
            let came = match s.answer.as_deref() {
                Some(answer::OPENED) => "他点开看了",
                Some(answer::LESS) => "他说少提这类",
                Some(_) => "他没点开",
                None => "还没看到",
            };
            format!("- {}（{came}）\n", s.hook)
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    Wait,
    /// Nobody was at the computer while it showed.
    Away,
    /// They were there and let it go.
    Passed,
    /// They are back and have not seen it.
    Back,
}

/// What became of a tip that showed `since_ms` ago, from how long the computer has been idle.
pub fn after_showing(idle_ms: u64, since_ms: u64, away: bool, away_after_ms: u64) -> After {
    if idle_ms >= away_after_ms {
        After::Away
    } else if idle_ms >= since_ms {
        After::Wait
    } else if away {
        After::Back
    } else {
        After::Passed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(at: i64, hook: &str, answer: Option<&str>) -> Said {
        Said { at, kind: crate::storage::tips::TIP.into(), hook: hook.into(), answer: answer.map(Into::into) }
    }

    #[test]
    fn only_what_cannot_wait_is_said_at_once() {
        use TipPace::*;
        for pace in [Few, Balanced, More] {
            assert!(aloud(pace, true, 0, None, 0));
            assert!(!aloud(pace, true, 0, Some(0), MINUTE));
        }
        assert!(!aloud(Few, false, 0, None, 0) && !aloud(Balanced, false, 0, None, 0) && aloud(More, false, 0, None, 0));
        assert!(aloud(Balanced, true, 0, Some(0), 5 * MINUTE));
        // Passed over again and again, it holds back; urgent ones less so.
        assert!(!aloud(Balanced, true, 4, Some(0), 19 * MINUTE) && aloud(Balanced, true, 99, Some(0), 20 * MINUTE));
        assert!(!aloud(More, false, 3, Some(0), 79 * MINUTE) && aloud(More, false, 99, Some(0), 80 * MINUTE));
        assert!(!brings_up(Few, 0, None, 0) && brings_up(Balanced, 0, None, 0));
        assert!(!brings_up(Balanced, 1, Some(0), 39 * MINUTE) && brings_up(Balanced, 1, Some(0), 40 * MINUTE));
    }

    #[test]
    fn small_talk_nobody_answers_fades() {
        assert_eq!([0, 1, 2, 4, 6, 8, 99].map(|p| chat_gap(4, p) / MINUTE), [15, 15, 30, 60, 120, 240, 240]);
        assert_eq!(chat_gap(1, 0), HOUR);
        assert!(chat_welcome(&[], None, 0) && !chat_welcome(&[], Some(0), 14 * MINUTE) && chat_welcome(&[], Some(0), 15 * MINUTE));
        let mut line = said(0, "歇会儿", Some(answer::LESS));
        assert!(chat_welcome(&[line.clone()], None, HOUR));
        line.kind = CHAT.into();
        assert!(!chat_welcome(&[line.clone()], None, HOUR) && chat_welcome(&[line], None, 13 * HOUR));
    }

    #[test]
    fn a_point_made_before_rests() {
        let before = [said(0, "Cargo 构建失败", Some(answer::PASSED))];
        assert!(already_said("构建失败", false, &before, 5 * HOUR) && !already_said("构建失败", false, &before, 6 * HOUR));
        assert!(already_said("构建失败", true, &before, 44 * MINUTE) && !already_said("构建失败", true, &before, 45 * MINUTE));
        assert!(!already_said("测试全部通过", false, &before, MINUTE));
        let waved_away = [said(0, "Cargo 构建失败", Some(answer::LESS))];
        assert!(already_said("构建失败", true, &waved_away, 2 * 24 * HOUR) && !already_said("构建失败", true, &waved_away, LESS_SECS));
        assert_eq!(said_today(&before), "- Cargo 构建失败（他没点开）\n");
    }

    #[test]
    fn a_tip_shown_to_an_empty_chair_is_shown_again() {
        let at = |idle: u64, since: u64, away| after_showing(idle * 1000, since * 1000, away, 90_000);
        // Nothing touched since it showed: they may be reading, or gone.
        assert_eq!(at(25, 10, false), After::Wait);
        assert_eq!(at(3, 10, false), After::Passed);
        assert_eq!(at(95, 80, false), After::Away);
        assert_eq!(at(1, 900, true), After::Back);
    }
}
