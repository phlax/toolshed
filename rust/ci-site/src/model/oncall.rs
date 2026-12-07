//! Who is on-call: the rotation of maintainers, a week each, and the overrides of it, as they
//! are kept beside the site as `oncall/rotation.json`, and what is worked out from them.
//!
//! The rotation, its overrides, and that changing it should not change who is on-call soon are
//! as Raven Black proposed them for Envoy (envoyproxy/envoy#43771).

use super::{day_number, day_numbered};
use serde::Deserialize;
use std::collections::BTreeSet;

/// Some days that someone is on-call for, whoever's week they are in.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Override {
    pub start_date: String,
    pub duration_days: u32,
    pub oncall: String,
    pub reason: Option<String>,
}

impl Override {
    /// Its first day, and the day after its last.
    fn days(&self) -> Option<(i64, i64)> {
        let start = day_number(&self.start_date)?;
        Some((start, start + i64::from(self.duration_days)))
    }
}

/// The rotation: who is on-call, by GitHub login, for a week each from `start_date`, in turn.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Rotation {
    pub start_date: String,
    /// When it was last changed.
    pub updated: String,
    pub rotation: Vec<String>,
    pub overrides: Vec<Override>,
    /// Where it is kept, and changed.
    pub source: Option<String>,
}

/// Some days in a row, of a week, that someone is on-call for.
#[derive(Clone, Debug, PartialEq)]
pub struct Shift {
    pub start: String,
    pub last: String,
    pub oncall: String,
    /// Whose days they are by the rotation, if they are someone else's.
    pub covering: Option<String>,
    /// Why they are overridden, if they are and it is said.
    pub reason: Option<String>,
}

impl Shift {
    /// The day after its last, which is when the next starts.
    pub fn until(&self) -> String {
        day_number(&self.last).map_or_else(|| self.last.clone(), |last| day_numbered(last + 1))
    }
}

impl Rotation {
    /// The first day of the week a day is in, and whose it is by the rotation alone.
    fn week(&self, day: i64) -> Option<(i64, &str)> {
        let start = day_number(&self.start_date)?;
        let seats = i64::try_from(self.rotation.len()).ok().filter(|seats| *seats > 0)?;
        let week = (day - start).div_euclid(7);
        Some((start + week * 7, self.rotation[week.rem_euclid(seats) as usize].as_str()))
    }

    /// The override of a day, if it has one: the first of them, if they overlap.
    fn override_on(&self, day: i64) -> Option<usize> {
        self.overrides.iter().position(|o| o.days().is_some_and(|(start, end)| start <= day && day < end))
    }

    /// Who is on-call on a day (`YYYY-MM-DD`).
    pub fn oncall(&self, day: &str) -> Option<&str> {
        let day = day_number(day)?;
        match self.override_on(day) {
            Some(index) => Some(self.overrides[index].oncall.as_str()),
            None => self.week(day).map(|(_, seat)| seat),
        }
    }

    /// The shifts of the days from `from` up to `until`: a week each, or the parts of one that
    /// has an override.
    fn shifts_between(&self, from: i64, until: i64) -> Vec<Shift> {
        let mut shifts: Vec<Shift> = Vec::new();
        let mut last_key = None;
        for day in from..until {
            let Some((week, seat)) = self.week(day) else { break };
            let overridden = self.override_on(day);
            let key = (week, overridden);
            if last_key == Some(key)
                && let Some(shift) = shifts.last_mut()
            {
                shift.last = day_numbered(day);
                continue;
            }
            last_key = Some(key);
            let over = overridden.map(|index| &self.overrides[index]);
            let oncall = over.map_or(seat, |o| o.oncall.as_str());
            shifts.push(Shift {
                start: day_numbered(day),
                last: day_numbered(day),
                oncall: oncall.to_string(),
                covering: (oncall != seat).then(|| seat.to_string()),
                reason: over.and_then(|o| o.reason.clone()),
            });
        }
        shifts
    }

    /// The shifts of some weeks, from the one a day (`YYYY-MM-DD`) is in.
    pub fn shifts(&self, day: &str, weeks: u32) -> Vec<Shift> {
        let Some((week, _)) = day_number(day).and_then(|day| self.week(day)) else {
            return Vec::new();
        };
        self.shifts_between(week, week + i64::from(weeks) * 7)
    }

    /// What is wrong with it, if anything is, as it is changed by hand.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if day_number(&self.start_date).is_none() {
            problems.push(format!("It starts from \"{}\", which is not a day.", self.start_date));
        }
        if self.rotation.is_empty() {
            problems.push("There is nobody in it.".to_string());
        }
        let mut seen = BTreeSet::new();
        for login in &self.rotation {
            if !seen.insert(login) {
                problems.push(format!("{login} is in it more than once."));
            }
        }
        let mut days: Vec<(i64, i64, &Override)> = Vec::new();
        for over in &self.overrides {
            match over.days().filter(|(start, end)| end > start) {
                Some((start, end)) => days.push((start, end, over)),
                None => problems.push(format!(
                    "The override of {} from \"{}\" for {} days has no days.",
                    over.oncall, over.start_date, over.duration_days
                )),
            }
        }
        days.sort_by_key(|(start, ..)| *start);
        for pair in days.windows(2) {
            if pair[1].0 < pair[0].1 {
                problems.push(format!(
                    "The overrides of {} from {} and of {} from {} overlap.",
                    pair[0].2.oncall, pair[0].2.start_date, pair[1].2.oncall, pair[1].2.start_date
                ));
            }
        }
        problems
    }

    /// The first days of the weeks which have an override in them.
    fn overridden_weeks(&self) -> BTreeSet<i64> {
        self.overrides
            .iter()
            .filter_map(Override::days)
            .flat_map(|(start, end)| start..end)
            .filter_map(|day| self.week(day).map(|(week, _)| week))
            .collect()
    }

    /// The rotation as a calendar (RFC 5545), to be subscribed to: an event for each of those in
    /// it, which recurs, and events for the shifts of the weeks which have overrides, which are
    /// left out of those.
    pub fn ical(&self) -> String {
        let date = |day: i64| day_numbered(day).replace('-', "");
        let stamp = format!("{}T000000Z", day_number(&self.updated).map_or_else(|| "19700101".to_string(), date));
        let mut lines: Vec<String> = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Envoy//On-call rotation//EN", "X-WR-CALNAME:Envoy on-call"]
            .map(String::from)
            .into();
        let overridden = self.overridden_weeks();
        let start = day_number(&self.start_date).filter(|_| !self.rotation.is_empty());
        let seats = self.rotation.len() as i64;
        for (seat, login) in self.rotation.iter().enumerate() {
            let Some(first) = start.map(|start| start + seat as i64 * 7) else { break };
            let left_out: Vec<String> = overridden
                .iter()
                .filter(|week| **week >= first && (**week - first) % (seats * 7) == 0)
                .map(|week| date(*week))
                .collect();
            lines.extend([
                "BEGIN:VEVENT".to_string(),
                format!("UID:envoy-oncall-{login}"),
                format!("DTSTAMP:{stamp}"),
                format!("DTSTART;VALUE=DATE:{}", date(first)),
                "DURATION:P1W".to_string(),
                format!("RRULE:FREQ=WEEKLY;INTERVAL={seats}"),
            ]);
            if !left_out.is_empty() {
                lines.push(format!("EXDATE;VALUE=DATE:{}", left_out.join(",")));
            }
            lines.extend([format!("SUMMARY:Envoy on-call ({login})"), "END:VEVENT".to_string()]);
        }
        for shift in overridden.iter().flat_map(|week| self.shifts_between(*week, *week + 7)) {
            let (Some(first), Some(last)) = (day_number(&shift.start), day_number(&shift.last)) else { continue };
            lines.extend([
                "BEGIN:VEVENT".to_string(),
                format!("UID:envoy-oncall-{}-{}", shift.oncall, date(first)),
                format!("DTSTAMP:{stamp}"),
                format!("DTSTART;VALUE=DATE:{}", date(first)),
                format!("DURATION:P{}D", last - first + 1),
                format!("SUMMARY:Envoy on-call ({})", shift.oncall),
                "END:VEVENT".to_string(),
            ]);
        }
        lines.push("END:VCALENDAR".to_string());
        lines.iter().map(|line| format!("{line}\r\n")).collect()
    }
}

/// The shift a day (`YYYY-MM-DD`) is in, of some which are in order, and the one after it.
pub fn now_and_next<'a>(shifts: &'a [Shift], day: &str) -> (Option<&'a Shift>, Option<&'a Shift>) {
    let now = shifts.iter().position(|shift| shift.start.as_str() <= day && day <= shift.last.as_str());
    (now.map(|index| &shifts[index]), now.and_then(|index| shifts.get(index + 1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rotation(overrides: &str) -> Rotation {
        serde_json::from_str(&format!(
            r#"{{"start_date": "2026-11-29", "updated": "2026-12-01", "rotation": ["ann", "bob", "cat"],
                 "unknown": 1, "overrides": [{overrides}]}}"#
        ))
        .unwrap()
    }

    fn told(shifts: &[Shift]) -> Vec<String> {
        shifts
            .iter()
            .map(|s| match &s.covering {
                Some(covering) => format!("{}..{} {} for {covering}", s.start, &s.last[8..], s.oncall),
                None => format!("{}..{} {}", s.start, &s.last[8..], s.oncall),
            })
            .collect()
    }

    #[test]
    fn a_week_each_in_turn() {
        let rotation = rotation("");
        assert_eq!(rotation.oncall("2026-11-29"), Some("ann"));
        assert_eq!(rotation.oncall("2026-12-05"), Some("ann"));
        assert_eq!(rotation.oncall("2026-12-06"), Some("bob"));
        assert_eq!(rotation.oncall("2026-12-20"), Some("ann"));
        // Before it starts, it is as it would have been.
        assert_eq!(rotation.oncall("2026-11-28"), Some("cat"));
        assert_eq!(rotation.oncall("2026-11-08"), Some("ann"));
        assert_eq!(rotation.oncall("someday"), None);
        assert_eq!(
            told(&rotation.shifts("2026-12-09", 4)),
            vec!["2026-12-06..12 bob", "2026-12-13..19 cat", "2026-12-20..26 ann", "2026-12-27..02 bob"]
        );
        assert_eq!(rotation.shifts("2026-12-09", 1)[0].until(), "2026-12-13");
        assert!(rotation.problems().is_empty());
    }

    #[test]
    fn overrides_are_parts_of_weeks() {
        let rotation = rotation(
            r#"{"start_date": "2026-12-08", "duration_days": 3, "oncall": "dan", "reason": "bob is away"},
               {"start_date": "2026-12-18", "duration_days": 4, "oncall": "ann"},
               {"start_date": "2026-12-27", "duration_days": 7, "oncall": "bob", "reason": "kept as it was"}"#,
        );
        assert_eq!(rotation.oncall("2026-12-07"), Some("bob"));
        assert_eq!(rotation.oncall("2026-12-08"), Some("dan"));
        assert_eq!(rotation.oncall("2026-12-10"), Some("dan"));
        assert_eq!(rotation.oncall("2026-12-11"), Some("bob"));
        let shifts = rotation.shifts("2026-12-06", 4);
        assert_eq!(
            told(&shifts),
            vec![
                "2026-12-06..07 bob",
                "2026-12-08..10 dan for bob",
                "2026-12-11..12 bob",
                "2026-12-13..17 cat",
                // An override is of the weeks it is in, a part each.
                "2026-12-18..19 ann for cat",
                "2026-12-20..21 ann",
                "2026-12-22..26 ann",
                "2026-12-27..02 bob",
            ]
        );
        assert_eq!(shifts[1].reason.as_deref(), Some("bob is away"));
        assert_eq!(shifts[0].reason, None);
        // Those of who is on-call anyway are overrides still, with their reason.
        assert_eq!(shifts[7].reason.as_deref(), Some("kept as it was"));
        assert!(rotation.problems().is_empty());
    }

    #[test]
    fn who_is_on_now_and_next() {
        let rotation = rotation(r#"{"start_date": "2026-12-08", "duration_days": 3, "oncall": "dan"}"#);
        let shifts = rotation.shifts("2026-12-09", 2);
        let (now, next) = now_and_next(&shifts, "2026-12-09");
        assert_eq!(now.map(|s| s.oncall.as_str()), Some("dan"));
        assert_eq!(next.map(|s| (s.oncall.as_str(), s.start.as_str())), Some(("bob", "2026-12-11")));
        let (now, next) = now_and_next(&shifts, "2026-12-19");
        assert_eq!(now.map(|s| s.oncall.as_str()), Some("cat"));
        assert_eq!(next, None);
        assert_eq!(now_and_next(&shifts, "2027-01-01"), (None, None));
    }

    #[test]
    fn what_is_wrong_with_it() {
        let empty = Rotation::default();
        assert_eq!(empty.oncall("2026-12-07"), None);
        assert!(empty.shifts("2026-12-07", 4).is_empty());
        assert_eq!(empty.problems(), vec!["It starts from \"\", which is not a day.", "There is nobody in it."]);
        assert!(empty.ical().starts_with("BEGIN:VCALENDAR\r\n"));
        let mut wrong = rotation(
            r#"{"start_date": "2026-12-08", "duration_days": 3, "oncall": "dan"},
               {"start_date": "2026-12-10", "duration_days": 2, "oncall": "eve"},
               {"start_date": "2026-12-32", "duration_days": 2, "oncall": "fay"},
               {"start_date": "2026-12-20", "oncall": "gus"}"#,
        );
        wrong.rotation.push("ann".into());
        assert_eq!(
            wrong.problems(),
            vec![
                "ann is in it more than once.",
                "The override of fay from \"2026-12-32\" for 2 days has no days.",
                "The override of gus from \"2026-12-20\" for 0 days has no days.",
                "The overrides of dan from 2026-12-08 and of eve from 2026-12-10 overlap.",
            ]
        );
        // The first of those which overlap is the one there is.
        assert_eq!(wrong.oncall("2026-12-10"), Some("dan"));
        assert_eq!(wrong.oncall("2026-12-11"), Some("eve"));
    }

    #[test]
    fn as_a_calendar() {
        let plain = rotation("").ical();
        assert_eq!(
            plain,
            [
                "BEGIN:VCALENDAR",
                "VERSION:2.0",
                "PRODID:-//Envoy//On-call rotation//EN",
                "X-WR-CALNAME:Envoy on-call",
                "BEGIN:VEVENT",
                "UID:envoy-oncall-ann",
                "DTSTAMP:20261201T000000Z",
                "DTSTART;VALUE=DATE:20261129",
                "DURATION:P1W",
                "RRULE:FREQ=WEEKLY;INTERVAL=3",
                "SUMMARY:Envoy on-call (ann)",
                "END:VEVENT",
                "BEGIN:VEVENT",
                "UID:envoy-oncall-bob",
                "DTSTAMP:20261201T000000Z",
                "DTSTART;VALUE=DATE:20261206",
                "DURATION:P1W",
                "RRULE:FREQ=WEEKLY;INTERVAL=3",
                "SUMMARY:Envoy on-call (bob)",
                "END:VEVENT",
                "BEGIN:VEVENT",
                "UID:envoy-oncall-cat",
                "DTSTAMP:20261201T000000Z",
                "DTSTART;VALUE=DATE:20261213",
                "DURATION:P1W",
                "RRULE:FREQ=WEEKLY;INTERVAL=3",
                "SUMMARY:Envoy on-call (cat)",
                "END:VEVENT",
                "END:VCALENDAR",
                "",
            ]
            .join("\r\n")
        );
        // A week which has an override is left out of whose it is, and is events of its own.
        // 2027-01-17 is a week of bob's as well, six after his first.
        let overridden = rotation(
            r#"{"start_date": "2026-12-08", "duration_days": 3, "oncall": "dan"},
               {"start_date": "2027-01-17", "duration_days": 7, "oncall": "cat"}"#,
        )
        .ical();
        let events: Vec<&str> = overridden.split("BEGIN:VEVENT\r\n").skip(1).collect();
        assert_eq!(events.len(), 7);
        assert!(!events[0].contains("EXDATE"));
        assert!(events[1].contains("DTSTART;VALUE=DATE:20261206\r\nDURATION:P1W\r\nRRULE:FREQ=WEEKLY;INTERVAL=3\r\nEXDATE;VALUE=DATE:20261206,20270117\r\n"));
        assert!(events[0].contains("RRULE") && !events[2].contains("EXDATE"));
        let single: Vec<String> = events[3..]
            .iter()
            .map(|event| event.lines().filter(|l| !l.starts_with("DTSTAMP") && !l.starts_with("END")).collect::<Vec<_>>().join(" "))
            .collect();
        assert_eq!(
            single,
            vec![
                "UID:envoy-oncall-bob-20261206 DTSTART;VALUE=DATE:20261206 DURATION:P2D SUMMARY:Envoy on-call (bob)",
                "UID:envoy-oncall-dan-20261208 DTSTART;VALUE=DATE:20261208 DURATION:P3D SUMMARY:Envoy on-call (dan)",
                "UID:envoy-oncall-bob-20261211 DTSTART;VALUE=DATE:20261211 DURATION:P2D SUMMARY:Envoy on-call (bob)",
                "UID:envoy-oncall-cat-20270117 DTSTART;VALUE=DATE:20270117 DURATION:P7D SUMMARY:Envoy on-call (cat)",
            ]
        );
    }
}
