//! The temporary mute: the choices and how its end reads.
use chrono::{DateTime, Days, Local, NaiveTime, TimeZone};
use mini_display_core::config::MUTE_ON;

/// What the panel's speaker asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Sounds back on.
    Off,
    /// One hour.
    Hour,
    /// Until the next 8 AM.
    Morning,
    /// Until someone turns the sounds back on.
    On,
}

impl Choice {
    /// By its place in the panel's menu.
    pub fn from_menu(i: i32) -> Option<Self> {
        [Self::Hour, Self::Morning, Self::On].get(usize::try_from(i).ok()?).copied()
    }

    /// The `mute_until` setting when picked at `now`.
    pub fn until(self, now: DateTime<Local>) -> Option<i64> {
        match self {
            Self::Off => None,
            Self::Hour => Some(now.timestamp() + 3600),
            Self::Morning => Some(morning(now).timestamp()),
            Self::On => Some(MUTE_ON),
        }
    }
}

fn morning<Z: TimeZone>(now: DateTime<Z>) -> DateTime<Z> {
    let eight = NaiveTime::from_hms_opt(8, 0, 0).expect("a time");
    let today = now.date_naive();
    [today, today + Days::new(1)]
        .into_iter()
        .filter_map(|day| now.timezone().from_local_datetime(&day.and_time(eight)).earliest())
        .find(|at| *at > now)
        .unwrap_or_else(|| now + chrono::Duration::hours(8))
}

/// "11:45 PM" or "23:45" as this Mac writes it, empty for no end.
pub fn end_text(until: i64) -> String {
    let format = if mini_display_core::platform::prefers_12h() { "%-I:%M %p" } else { "%H:%M" };
    match DateTime::from_timestamp(until, 0) {
        Some(at) if until != MUTE_ON => at.with_timezone(&Local).format(format).to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morning_is_the_next_eight_oclock() {
        let zone = chrono::FixedOffset::west_opt(5 * 3600).unwrap();
        let at = |d, h, m| zone.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap();
        assert_eq!(morning(at(23, 23, 10)), at(24, 8, 0));
        assert_eq!(morning(at(24, 1, 0)), at(24, 8, 0), "after midnight it is the same day");
        assert_eq!(morning(at(24, 8, 0)), at(25, 8, 0));
        assert_eq!(end_text(MUTE_ON), "");
        assert_eq!((Choice::from_menu(-1), Choice::from_menu(2)), (None, Some(Choice::On)));
    }
}
