use chrono::{
    DateTime, Datelike, Duration, Local, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone,
};

use crate::model::{ScheduleMode, ScheduleSpec};

fn parse_time(value: &str) -> Option<NaiveTime> {
    let value = value.trim();
    NaiveTime::parse_from_str(value, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(value, "%H:%M:%S"))
        .ok()
}

fn resolve_local(naive: NaiveDateTime) -> Option<DateTime<Local>> {
    match Local.from_local_datetime(&naive) {
        LocalResult::Single(value) => Some(value),
        LocalResult::Ambiguous(a, b) => Some(a.min(b)),
        LocalResult::None => {
            // DST spring-forward gap: move to the first valid instant.
            for minutes in [30_i64, 60, 90, 120, 180] {
                if let LocalResult::Single(value) =
                    Local.from_local_datetime(&(naive + Duration::minutes(minutes)))
                {
                    return Some(value);
                }
            }
            None
        }
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let first_next = NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year, month, 28).expect("valid date"));
    (first_next - Duration::days(1)).day()
}

/// Calculates the next wall-clock occurrence strictly after `now`.
///
/// The schedule is stored as a small, human-editable structure rather than an
/// RRULE string: it covers daily / selected weekdays / monthly / every N hours
/// and is trivial to render in the UI.
pub fn next_occurrence(spec: &ScheduleSpec, now: DateTime<Local>) -> Option<DateTime<Local>> {
    if !spec.enabled {
        return None;
    }

    match spec.mode {
        ScheduleMode::Daily => {
            let time = parse_time(&spec.time)?;
            let today = resolve_local(now.date_naive().and_time(time))?;
            if today > now {
                Some(today)
            } else {
                resolve_local((now.date_naive() + Duration::days(1)).and_time(time))
            }
        }
        ScheduleMode::Weekly => {
            let time = parse_time(&spec.time)?;
            let weekdays = if spec.weekdays.is_empty() {
                vec![1, 2, 3, 4, 5, 6, 7]
            } else {
                spec.weekdays.clone()
            };
            for offset in 0..=8_i64 {
                let date = now.date_naive() + Duration::days(offset);
                if !weekdays.contains(&(date.weekday().number_from_monday() as u8)) {
                    continue;
                }
                if let Some(candidate) = resolve_local(date.and_time(time)) {
                    if candidate > now {
                        return Some(candidate);
                    }
                }
            }
            None
        }
        ScheduleMode::Monthly => {
            let time = parse_time(&spec.time)?;
            let mut year = now.year();
            let mut month = now.month();
            for _ in 0..=24 {
                let day = spec.day_of_month.clamp(1, days_in_month(year, month) as u8);
                if let Some(date) = NaiveDate::from_ymd_opt(year, month, day as u32) {
                    if let Some(candidate) = resolve_local(date.and_time(time)) {
                        if candidate > now {
                            return Some(candidate);
                        }
                    }
                }
                if month == 12 {
                    month = 1;
                    year += 1;
                } else {
                    month += 1;
                }
            }
            None
        }
        ScheduleMode::EveryHours => {
            let step = spec.every_hours.clamp(1, 24 * 7) as i64;
            let midnight = resolve_local(
                now.date_naive()
                    .and_hms_opt(0, 0, 0)
                    .expect("midnight is valid"),
            )
            .unwrap_or(now);
            let elapsed_hours = now.signed_duration_since(midnight).num_hours().max(0);
            let next_step = ((elapsed_hours / step) + 1) * step;
            let naive = now
                .date_naive()
                .and_hms_opt(0, 0, 0)
                .expect("midnight is valid")
                + Duration::hours(next_step);
            resolve_local(naive)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Timelike};

    fn at(hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 6, 15, hour, minute, 0)
            .single()
            .expect("valid local time")
    }

    #[test]
    fn disabled_schedule_has_no_next_occurrence() {
        let spec = ScheduleSpec::default();
        assert!(next_occurrence(&spec, at(12, 0)).is_none());
    }

    #[test]
    fn daily_moves_to_tomorrow_after_time() {
        let spec = ScheduleSpec {
            enabled: true,
            mode: ScheduleMode::Daily,
            time: "03:00".into(),
            ..Default::default()
        };
        let next = next_occurrence(&spec, at(12, 0)).expect("next");
        assert_eq!(
            next.date_naive(),
            at(12, 0).date_naive() + Duration::days(1)
        );
        assert_eq!(next.hour(), 3);
    }

    #[test]
    fn weekly_selects_requested_weekday() {
        // 2026-06-15 is Monday.
        let spec = ScheduleSpec {
            enabled: true,
            mode: ScheduleMode::Weekly,
            time: "05:30".into(),
            weekdays: vec![3], // Wednesday
            ..Default::default()
        };
        let next = next_occurrence(&spec, at(12, 0)).expect("next");
        assert_eq!(next.weekday(), chrono::Weekday::Wed);
        assert_eq!(next.hour(), 5);
        assert_eq!(next.minute(), 30);
    }

    #[test]
    fn monthly_clamps_day_to_end_of_month() {
        let spec = ScheduleSpec {
            enabled: true,
            mode: ScheduleMode::Monthly,
            time: "01:00".into(),
            day_of_month: 31,
            ..Default::default()
        };
        let next = next_occurrence(&spec, at(12, 0)).expect("next");
        assert_eq!(next.day(), 30); // June has 30 days
    }

    #[test]
    fn every_hours_aligns_to_clock() {
        let spec = ScheduleSpec {
            enabled: true,
            mode: ScheduleMode::EveryHours,
            every_hours: 6,
            ..Default::default()
        };
        let next = next_occurrence(&spec, at(7, 10)).expect("next");
        assert_eq!(next.hour(), 12);
        assert_eq!(next.minute(), 0);
    }
}
