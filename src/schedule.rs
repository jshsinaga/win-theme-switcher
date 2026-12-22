//! Pure schedule logic: time-of-day values, the theme the schedule expects, and the decision
//! whether a scheduled boundary has been crossed since the last check.
//!
//! Nothing here touches the clock, the registry or the config file; callers pass `now`, which
//! keeps every rule unit-testable without waiting for real time.

use std::fmt;
use std::time::Duration;

use chrono::{NaiveDateTime, NaiveTime, Timelike};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::theme::Theme;

/// Longest the scheduler sleeps between checks, even when the next boundary is far away.
pub const MAX_TICK_GAP: Duration = Duration::from_secs(60);
/// Shortest sleep, so a boundary a fraction of a second away is not missed by a tight loop.
pub const MIN_TICK_GAP: Duration = Duration::from_secs(1);
/// Minute stepper increment: minutes snap to this grid.
pub const MINUTE_STEP: i32 = 5;

/// A wall-clock time of day (24-hour, minute precision).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimeOfDay {
    hour: u8,
    minute: u8,
}

impl TimeOfDay {
    /// Panics when `hour >= 24` or `minute >= 60`; use [`TimeOfDay::parse`] for untrusted input.
    pub const fn new(hour: u8, minute: u8) -> Self {
        assert!(hour < 24 && minute < 60, "time of day out of range");
        Self { hour, minute }
    }

    /// Parses `H:MM` or `HH:MM` (24-hour clock, digits only).
    pub fn parse(text: &str) -> Result<Self, TimeError> {
        let invalid = || TimeError(format!("invalid time {text:?}: expected HH:MM (24-hour)"));
        let (hours, minutes) = text.split_once(':').ok_or_else(invalid)?;
        if hours.is_empty() || hours.len() > 2 || minutes.len() != 2 {
            return Err(invalid());
        }
        if !hours.bytes().all(|b| b.is_ascii_digit())
            || !minutes.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(invalid());
        }
        let hour: u8 = hours.parse().map_err(|_| invalid())?;
        let minute: u8 = minutes.parse().map_err(|_| invalid())?;
        if hour >= 24 || minute >= 60 {
            return Err(invalid());
        }
        Ok(Self { hour, minute })
    }

    pub const fn hour(self) -> u8 {
        self.hour
    }

    pub const fn minute(self) -> u8 {
        self.minute
    }

    /// Minutes since midnight, `0..1440`.
    pub const fn minutes(self) -> u16 {
        self.hour as u16 * 60 + self.minute as u16
    }

    /// Time of day of a local wall-clock timestamp.
    pub fn from_naive(at: NaiveDateTime) -> Self {
        Self {
            hour: at.hour() as u8,
            minute: at.minute() as u8,
        }
    }

    pub fn to_naive(self) -> NaiveTime {
        // `TimeOfDay`'s invariants guarantee a valid `NaiveTime`; values come only from `new`
        // and `parse`.
        NaiveTime::from_hms_opt(self.hour as u32, self.minute as u32, 0)
            .expect("TimeOfDay always holds a valid hour and minute")
    }

    /// Adds `delta` hours, wrapping around midnight and keeping the minute.
    pub fn step_hours(self, delta: i32) -> Self {
        let hour = (i32::from(self.hour) + delta).rem_euclid(24) as u8;
        Self {
            hour,
            minute: self.minute,
        }
    }

    /// Adds `delta` minutes within the same hour (wrapping at 60) and snaps to
    /// [`MINUTE_STEP`], so `07:03` steps up to `07:05` and down to `07:00`.
    pub fn step_minutes(self, delta: i32) -> Self {
        let raw = (i32::from(self.minute) + delta).rem_euclid(60);
        let minute = (raw / MINUTE_STEP * MINUTE_STEP) as u8;
        Self {
            hour: self.hour,
            minute,
        }
    }
}

impl fmt::Display for TimeOfDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

impl Serialize for TimeOfDay {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for TimeOfDay {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeError(String);

impl fmt::Display for TimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TimeError {}

/// The two daily switch times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduleTimes {
    pub light_at: TimeOfDay,
    pub dark_at: TimeOfDay,
}

impl ScheduleTimes {
    pub const fn new(light_at: TimeOfDay, dark_at: TimeOfDay) -> Self {
        Self { light_at, dark_at }
    }
}

/// Theme the schedule expects at `at`.
///
/// Works for both orders: `light_at < dark_at` (light during the day) and `dark_at < light_at`
/// (the light window wraps past midnight). A boundary belongs to the window it starts, so at
/// exactly `light_at` the answer is [`Theme::Light`]. Equal times mean "always light"; the
/// settings UI refuses to save equal times.
pub fn expected(at: TimeOfDay, light_at: TimeOfDay, dark_at: TimeOfDay) -> Theme {
    let now = at.minutes();
    let light = light_at.minutes();
    let dark = dark_at.minutes();
    if light == dark {
        return Theme::Light;
    }
    let is_light = if light < dark {
        light <= now && now < dark
    } else {
        now >= light || now < dark
    };
    if is_light { Theme::Light } else { Theme::Dark }
}

/// The most recent scheduled boundary at or before `now`, paired with the theme it switches to.
///
/// Looking at today's and yesterday's boundaries covers both orders and midnight without special
/// cases. When both times are equal, the earlier boundary in the list (light) wins.
pub fn latest_boundary(
    now: NaiveDateTime,
    light_at: TimeOfDay,
    dark_at: TimeOfDay,
) -> (NaiveDateTime, Theme) {
    let today = now.date();
    let yesterday = today.pred_opt().unwrap_or(today);
    let mut best: Option<(NaiveDateTime, Theme)> = None;
    for (date, at, theme) in [
        (today, light_at, Theme::Light),
        (today, dark_at, Theme::Dark),
        (yesterday, light_at, Theme::Light),
        (yesterday, dark_at, Theme::Dark),
    ] {
        let candidate = date.and_time(at.to_naive());
        if candidate > now {
            continue;
        }
        let better = match best {
            None => true,
            Some((time, current)) => {
                candidate > time
                    || (candidate == time && theme == Theme::Light && current != Theme::Light)
            }
        };
        if better {
            best = Some((candidate, theme));
        }
    }
    best.expect("yesterday's boundaries are always at or before today")
}

/// How long the scheduler thread may sleep before its next check.
///
/// Caps at [`MAX_TICK_GAP`] so a wall-clock jump (resume from sleep, manual clock change) is
/// noticed within a minute, and wakes on the next boundary when it is closer than that.
pub fn next_sleep(now: NaiveDateTime, enabled: bool, times: ScheduleTimes) -> Duration {
    if !enabled {
        return MAX_TICK_GAP;
    }
    let today = now.date();
    let tomorrow = today.succ_opt().unwrap_or(today);
    let mut next: Option<NaiveDateTime> = None;
    for (date, at) in [
        (today, times.light_at),
        (today, times.dark_at),
        (tomorrow, times.light_at),
        (tomorrow, times.dark_at),
    ] {
        let candidate = date.and_time(at.to_naive());
        if candidate > now && next.is_none_or(|current| candidate < current) {
            next = Some(candidate);
        }
    }
    let Some(next) = next else {
        return MAX_TICK_GAP;
    };
    let wait = (next - now).to_std().unwrap_or(Duration::ZERO);
    wait.clamp(MIN_TICK_GAP, MAX_TICK_GAP)
}

/// What [`Scheduler::tick`] decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    /// Apply this theme now.
    Apply(Theme),
    /// Nothing scheduled happened since the last check.
    Idle,
}

/// Remembers the last handled boundary so the schedule applies a theme once when a boundary is
/// crossed, not on every tick.
///
/// A manual toggle is deliberately invisible to the scheduler: it does not move the last handled
/// boundary, so the manual choice stands until the next boundary. Turning the schedule on,
/// changing its times, or restarting re-baselines and applies the theme the schedule expects now.
#[derive(Debug, Default)]
pub struct Scheduler {
    armed: bool,
    times: Option<ScheduleTimes>,
    last_boundary: Option<NaiveDateTime>,
}

impl Scheduler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tick(&mut self, now: NaiveDateTime, enabled: bool, times: ScheduleTimes) -> Tick {
        if !enabled {
            self.armed = false;
            self.times = None;
            self.last_boundary = None;
            return Tick::Idle;
        }
        let (boundary, theme) = latest_boundary(now, times.light_at, times.dark_at);
        let fresh = !self.armed || self.times != Some(times);
        if fresh {
            self.armed = true;
            self.times = Some(times);
            self.last_boundary = Some(boundary);
            return Tick::Apply(expected(
                TimeOfDay::from_naive(now),
                times.light_at,
                times.dark_at,
            ));
        }
        match self.last_boundary {
            Some(last) if boundary <= last => Tick::Idle,
            _ => {
                self.last_boundary = Some(boundary);
                Tick::Apply(theme)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn hm(hour: u8, minute: u8) -> TimeOfDay {
        TimeOfDay::new(hour, minute)
    }

    fn at(day: u32, hour: u32, minute: u32, second: u32) -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, day)
            .unwrap()
            .and_hms_opt(hour, minute, second)
            .unwrap()
    }

    const DAY: ScheduleTimes = ScheduleTimes::new(hm(7, 0), hm(19, 0));
    const NIGHT_SHIFT: ScheduleTimes = ScheduleTimes::new(hm(22, 0), hm(6, 0));

    #[test]
    fn time_of_day_parses_and_formats() {
        assert_eq!(TimeOfDay::parse("07:00").unwrap(), hm(7, 0));
        assert_eq!(TimeOfDay::parse("7:05").unwrap(), hm(7, 5));
        assert_eq!(TimeOfDay::parse("23:59").unwrap(), hm(23, 59));
        assert_eq!(TimeOfDay::parse("00:00").unwrap(), hm(0, 0));
        assert_eq!(hm(7, 5).to_string(), "07:05");
        assert_eq!(hm(19, 0).minutes(), 19 * 60);
    }

    #[test]
    fn time_of_day_rejects_bad_input() {
        for bad in [
            "", "7", "24:00", "07:60", "7:5", "007:00", "-1:00", "07:00:00", "ab:cd", "07: 0",
            " 7:00", "07:+0",
        ] {
            assert!(TimeOfDay::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn steppers_wrap_and_snap_minutes_to_five() {
        assert_eq!(hm(23, 30).step_hours(1), hm(0, 30));
        assert_eq!(hm(0, 30).step_hours(-1), hm(23, 30));
        assert_eq!(hm(7, 3).step_minutes(MINUTE_STEP), hm(7, 5));
        assert_eq!(hm(7, 3).step_minutes(-MINUTE_STEP), hm(7, 55));
        assert_eq!(hm(7, 55).step_minutes(MINUTE_STEP), hm(7, 0));
        assert_eq!(hm(7, 10).step_minutes(-MINUTE_STEP), hm(7, 5));
    }

    #[test]
    fn expected_handles_daytime_order() {
        assert_eq!(expected(hm(6, 59), DAY.light_at, DAY.dark_at), Theme::Dark);
        assert_eq!(expected(hm(7, 0), DAY.light_at, DAY.dark_at), Theme::Light);
        assert_eq!(expected(hm(12, 0), DAY.light_at, DAY.dark_at), Theme::Light);
        assert_eq!(
            expected(hm(18, 59), DAY.light_at, DAY.dark_at),
            Theme::Light
        );
        assert_eq!(expected(hm(19, 0), DAY.light_at, DAY.dark_at), Theme::Dark);
        assert_eq!(expected(hm(23, 59), DAY.light_at, DAY.dark_at), Theme::Dark);
        assert_eq!(expected(hm(0, 0), DAY.light_at, DAY.dark_at), Theme::Dark);
    }

    #[test]
    fn expected_handles_overnight_wrap() {
        assert_eq!(
            expected(hm(21, 59), NIGHT_SHIFT.light_at, NIGHT_SHIFT.dark_at),
            Theme::Dark
        );
        assert_eq!(
            expected(hm(22, 0), NIGHT_SHIFT.light_at, NIGHT_SHIFT.dark_at),
            Theme::Light
        );
        assert_eq!(
            expected(hm(0, 0), NIGHT_SHIFT.light_at, NIGHT_SHIFT.dark_at),
            Theme::Light
        );
        assert_eq!(
            expected(hm(5, 59), NIGHT_SHIFT.light_at, NIGHT_SHIFT.dark_at),
            Theme::Light
        );
        assert_eq!(
            expected(hm(6, 0), NIGHT_SHIFT.light_at, NIGHT_SHIFT.dark_at),
            Theme::Dark
        );
        assert_eq!(
            expected(hm(12, 0), NIGHT_SHIFT.light_at, NIGHT_SHIFT.dark_at),
            Theme::Dark
        );
    }

    #[test]
    fn expected_with_equal_times_is_light() {
        assert_eq!(expected(hm(3, 0), hm(9, 0), hm(9, 0)), Theme::Light);
    }

    #[test]
    fn latest_boundary_picks_the_most_recent_switch() {
        // Just before the light switch: last switch was yesterday at 19:00.
        assert_eq!(
            latest_boundary(at(21, 6, 59, 59), DAY.light_at, DAY.dark_at),
            (at(20, 19, 0, 0), Theme::Dark)
        );
        // Exactly at the light switch.
        assert_eq!(
            latest_boundary(at(21, 7, 0, 0), DAY.light_at, DAY.dark_at),
            (at(21, 7, 0, 0), Theme::Light)
        );
        // After midnight: still yesterday's dark switch.
        assert_eq!(
            latest_boundary(at(21, 0, 30, 0), DAY.light_at, DAY.dark_at),
            (at(20, 19, 0, 0), Theme::Dark)
        );
        // Overnight schedule: yesterday's light switch is the latest at 03:00.
        assert_eq!(
            latest_boundary(at(21, 3, 0, 0), NIGHT_SHIFT.light_at, NIGHT_SHIFT.dark_at),
            (at(20, 22, 0, 0), Theme::Light)
        );
        assert_eq!(
            latest_boundary(at(21, 6, 0, 0), NIGHT_SHIFT.light_at, NIGHT_SHIFT.dark_at),
            (at(21, 6, 0, 0), Theme::Dark)
        );
    }

    #[test]
    fn scheduler_is_idle_while_the_schedule_is_off() {
        let mut s = Scheduler::new();
        assert_eq!(s.tick(at(21, 7, 0, 0), false, DAY), Tick::Idle);
        assert_eq!(s.tick(at(21, 19, 0, 0), false, DAY), Tick::Idle);
    }

    #[test]
    fn scheduler_applies_once_on_start_and_then_only_at_boundaries() {
        let mut s = Scheduler::new();
        assert_eq!(
            s.tick(at(21, 12, 0, 0), true, DAY),
            Tick::Apply(Theme::Light)
        );
        assert_eq!(s.tick(at(21, 12, 0, 15), true, DAY), Tick::Idle);
        assert_eq!(s.tick(at(21, 18, 59, 59), true, DAY), Tick::Idle);
        assert_eq!(
            s.tick(at(21, 19, 0, 0), true, DAY),
            Tick::Apply(Theme::Dark)
        );
        assert_eq!(s.tick(at(21, 19, 0, 30), true, DAY), Tick::Idle);
    }

    #[test]
    fn scheduler_applies_the_expected_theme_at_startup() {
        let mut s = Scheduler::new();
        assert_eq!(
            s.tick(at(21, 20, 0, 0), true, DAY),
            Tick::Apply(Theme::Dark)
        );
        let mut s = Scheduler::new();
        assert_eq!(
            s.tick(at(21, 3, 0, 0), true, NIGHT_SHIFT),
            Tick::Apply(Theme::Light)
        );
    }

    #[test]
    fn scheduler_catches_up_after_a_long_sleep() {
        let mut s = Scheduler::new();
        assert_eq!(
            s.tick(at(21, 12, 0, 0), true, DAY),
            Tick::Apply(Theme::Light)
        );
        // Laptop slept from noon to 20:00: the 19:00 boundary was crossed.
        assert_eq!(
            s.tick(at(21, 20, 0, 0), true, DAY),
            Tick::Apply(Theme::Dark)
        );
        // Slept past both boundaries, waking at 08:00 the next day.
        assert_eq!(
            s.tick(at(22, 8, 0, 0), true, DAY),
            Tick::Apply(Theme::Light)
        );
    }

    #[test]
    fn scheduler_survives_a_clock_moved_backwards_without_reapplying() {
        let mut s = Scheduler::new();
        assert_eq!(
            s.tick(at(21, 7, 0, 0), true, DAY),
            Tick::Apply(Theme::Light)
        );
        // Clock jumps back to before the boundary: nothing new happened.
        assert_eq!(s.tick(at(21, 6, 30, 0), true, DAY), Tick::Idle);
        // The boundary arrives again: already handled once, so no second apply.
        assert_eq!(s.tick(at(21, 7, 0, 0), true, DAY), Tick::Idle);
        // The next real boundary still fires.
        assert_eq!(
            s.tick(at(21, 19, 0, 0), true, DAY),
            Tick::Apply(Theme::Dark)
        );
    }

    #[test]
    fn disabling_then_enabling_reapplies_expected_theme() {
        let mut s = Scheduler::new();
        assert_eq!(
            s.tick(at(21, 12, 0, 0), true, DAY),
            Tick::Apply(Theme::Light)
        );
        assert_eq!(s.tick(at(21, 12, 1, 0), false, DAY), Tick::Idle);
        // Re-enabled at 20:00: the schedule expects dark, even though 19:00 was "handled"
        // before it was disabled.
        assert_eq!(
            s.tick(at(21, 20, 0, 0), true, DAY),
            Tick::Apply(Theme::Dark)
        );
    }

    #[test]
    fn changing_times_rebaselines_and_applies_now() {
        let mut s = Scheduler::new();
        assert_eq!(
            s.tick(at(21, 12, 0, 0), true, DAY),
            Tick::Apply(Theme::Light)
        );
        let earlier_dark = ScheduleTimes::new(hm(7, 0), hm(11, 0));
        assert_eq!(
            s.tick(at(21, 12, 0, 30), true, earlier_dark),
            Tick::Apply(Theme::Dark)
        );
        assert_eq!(s.tick(at(21, 12, 1, 0), true, earlier_dark), Tick::Idle);
    }

    #[test]
    fn next_sleep_wakes_at_near_boundaries_and_caps_at_a_minute() {
        assert_eq!(
            next_sleep(at(21, 6, 59, 30), true, DAY),
            Duration::from_secs(30)
        );
        assert_eq!(next_sleep(at(21, 6, 59, 59), true, DAY), MIN_TICK_GAP);
        assert_eq!(next_sleep(at(21, 12, 0, 0), true, DAY), MAX_TICK_GAP);
        assert_eq!(
            next_sleep(at(21, 18, 59, 50), true, DAY),
            Duration::from_secs(10)
        );
        // 23:59:40 -> next boundary is 00:00:00? No: 07:00 tomorrow, so cap at 60 s.
        assert_eq!(next_sleep(at(21, 23, 59, 40), true, DAY), MAX_TICK_GAP);
        // Off schedule: always the cap, regardless of proximity.
        assert_eq!(next_sleep(at(21, 6, 59, 30), false, DAY), MAX_TICK_GAP);
        // Night shift: 21:59:45 -> light boundary in 15 s.
        assert_eq!(
            next_sleep(at(21, 21, 59, 45), true, NIGHT_SHIFT),
            Duration::from_secs(15)
        );
    }

    #[test]
    fn scheduler_agrees_with_expected_across_a_full_day() {
        let mut s = Scheduler::new();
        let mut previous = expected(hm(0, 0), DAY.light_at, DAY.dark_at);
        assert_eq!(s.tick(at(21, 0, 0, 0), true, DAY), Tick::Apply(previous));
        for minute in 1..(24 * 60) {
            let now = at(21, 0, 0, 0) + chrono::Duration::minutes(i64::from(minute));
            let want = expected(
                hm((minute / 60) as u8, (minute % 60) as u8),
                DAY.light_at,
                DAY.dark_at,
            );
            let tick = s.tick(now, true, DAY);
            if want != previous {
                assert_eq!(tick, Tick::Apply(want), "switch at minute {minute}");
            } else {
                assert_eq!(tick, Tick::Idle, "steady at minute {minute}");
            }
            previous = want;
        }
    }
}
