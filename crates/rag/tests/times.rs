//! Which days a question means. Now is Wednesday 30 December 2026, 15:00 on site.

use chrono::{NaiveDate, NaiveDateTime, TimeZone};
use event_store::semantics::Semantics;
use rag::{question::Question, Config, Route};
use semantic_validator::Validator;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

struct Reader(Semantics, Validator, Config);

impl Reader {
    fn new() -> Self {
        Self(
            Semantics::load(format!("{ROOT}/semantics")).unwrap(),
            Validator::load(format!("{ROOT}/semantics"), format!("{ROOT}/policies")).unwrap(),
            Config::load(format!("{ROOT}/semantics/rag")).unwrap(),
        )
    }

    fn at(&self, t: &str) -> f64 {
        let t = NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").unwrap();
        self.0.timezone().from_local_datetime(&t).unwrap().timestamp() as f64
    }

    fn read_at(&self, now: &str, text: &str) -> Question {
        Question::read(text, self.at(now), &self.0, self.1.graph(), &[], &self.2)
    }

    fn read(&self, text: &str) -> Question {
        self.read_at("2026-12-30 15:00", text)
    }

    fn said(&self, t: f64) -> String {
        if t == 0.0 {
            return "-".into();
        }
        self.0.timezone().timestamp_opt(t as i64, 0).unwrap().format("%Y-%m-%d %H:%M").to_string()
    }

    fn range(&self, now: &str, text: &str) -> Option<(String, String)> {
        self.read_at(now, text).range.map(|(from, to)| (self.said(from), self.said(to)))
    }

    /// Asks "How many people were in the stock room <when>?" for each line: `when | from | to`
    fn check(&self, now: &str, lines: &str) {
        for line in lines.trim().lines() {
            let [when, from, to] = line.split('|').map(str::trim).collect::<Vec<_>>()[..] else { panic!("{line}") };
            let full = |t: &str| match t {
                "now" => now.to_string(),
                t if t.len() == 10 => format!("{t} 00:00"),
                t => t.to_string(),
            };
            let found = self.range(now, &format!("How many people were in the stock room {when}?"));
            assert_eq!(found, Some((full(from), full(to))), "{when}");
        }
    }
}

const NOW: &str = "2026-12-30 15:00";

#[test]
fn one_period() {
    Reader::new().check(
        NOW,
        "today | 2026-12-30 | 2026-12-31
         yesterday | 2026-12-29 | 2026-12-30
         the day before yesterday | 2026-12-28 | 2026-12-29
         yesterday evening | 2026-12-29 17:00 | 2026-12-30
         last night | 2026-12-29 18:00 | 2026-12-30 06:00
         this morning | 2026-12-30 05:00 | 2026-12-30 12:00
         on Friday | 2026-12-25 | 2026-12-26
         on Friday morning | 2026-12-25 05:00 | 2026-12-25 12:00
         last Friday night | 2026-12-25 18:00 | 2026-12-26 06:00
         last Wednesday | 2026-12-23 | 2026-12-24
         on 28 December | 2026-12-28 | 2026-12-29
         on the 28th of December | 2026-12-28 | 2026-12-29
         on December 28 2025 | 2025-12-28 | 2025-12-29
         on 2026-12-22 | 2026-12-22 | 2026-12-23
         on 31 December | 2025-12-31 | 2026-01-01
         3 days ago | 2026-12-27 | 2026-12-28
         a week ago | 2026-12-23 | 2026-12-24
         this week | 2026-12-28 | 2027-01-04
         last week | 2026-12-21 | 2026-12-28
         last weekend | 2026-12-26 | 2026-12-28
         in the last 7 days | 2026-12-23 15:00 | now
         in the past two weeks | 2026-12-16 15:00 | now
         in the past week | 2026-12-23 15:00 | now
         in the last hour | 2026-12-30 14:00 | now",
    );
}

#[test]
fn months_and_years() {
    Reader::new().check(
        NOW,
        "this month | 2026-12-01 | 2027-01-01
         last month | 2026-11-01 | 2026-12-01
         in December | 2026-12-01 | 2027-01-01
         last December | 2025-12-01 | 2026-01-01
         in March | 2026-03-01 | 2026-04-01
         in January 2027 | 2027-01-01 | 2027-02-01
         in the month of October | 2026-10-01 | 2026-11-01
         this year | 2026-01-01 | 2027-01-01
         last year | 2025-01-01 | 2026-01-01
         in 2025 | 2025-01-01 | 2026-01-01",
    );
}

#[test]
fn since_and_until() {
    Reader::new().check(
        NOW,
        "since Friday | 2026-12-25 | now
         since last Friday | 2026-12-25 | now
         since yesterday | 2026-12-29 | now
         since 24 December | 2026-12-24 | now
         since last week | 2026-12-21 | now
         since December | 2026-12-01 | now
         since the 24th of December | 2026-12-24 | now
         since 3 days | 2026-12-27 15:00 | now
         since 3pm yesterday | 2026-12-29 15:00 | now
         since yesterday at 15:00 | 2026-12-29 15:00 | now
         after 25 December | 2026-12-26 | now
         before Friday | - | 2026-12-25
         until Friday | - | 2026-12-26",
    );
}

#[test]
fn from_one_day_to_another() {
    Reader::new().check(
        NOW,
        "from 25 to 27 December | 2026-12-25 | 2026-12-28
         between 25 and 27 December | 2026-12-25 | 2026-12-28
         on 25-27 December | 2026-12-25 | 2026-12-28
         from December 25 to 27 | 2026-12-25 | 2026-12-28
         from 25 December to 27 December | 2026-12-25 | 2026-12-28
         from 2026-12-25 to 2026-12-27 | 2026-12-25 | 2026-12-28
         from 25 to 31 December | 2026-12-25 | 2027-01-01
         from 28 November to 3 December | 2026-11-28 | 2026-12-04
         from 25 December to 2 January | 2026-12-25 | 2027-01-03
         from 25 December 2025 to 2 January 2026 | 2025-12-25 | 2026-01-03
         from Monday to Tuesday | 2026-12-28 | 2026-12-30
         from Monday to Friday | 2026-12-21 | 2026-12-26
         from Friday to yesterday | 2026-12-25 | 2026-12-30
         from last week until today | 2026-12-21 | 2026-12-31
         on Saturday and Sunday | 2026-12-26 | 2026-12-28
         yesterday and today | 2026-12-29 | 2026-12-31",
    );
}

#[test]
fn a_new_year_and_a_leap_year() {
    let r = Reader::new();
    r.check(
        "2027-01-02 09:00",
        "this month | 2027-01-01 | 2027-02-01
         last month | 2026-12-01 | 2027-01-01
         in December | 2026-12-01 | 2027-01-01
         from 25 December to 1 January | 2026-12-25 | 2027-01-02
         since Friday | 2027-01-01 | now",
    );
    r.check("2028-03-31 09:00", "last month | 2028-02-01 | 2028-03-01\n on 29 February | 2028-02-29 | 2028-03-01");
    r.check("2027-03-31 09:00", "last month | 2027-02-01 | 2027-03-01\n on 29 February | 2024-02-29 | 2024-03-01");
}

#[test]
fn hours_of_a_day_stay_hours() {
    let r = Reader::new();
    for (text, clock) in [
        ("Who was in the stock room yesterday between 9 and 11?", (540, 660)),
        ("Who was in the stock room yesterday after 3pm?", (900, 1440)),
        ("Who was in the stock room yesterday at 15:00?", (900, 960)),
        ("Who was in the stock room yesterday before 6am?", (0, 360)),
    ] {
        let q = r.read(text);
        assert_eq!((q.clock, q.range.map(|x| r.said(x.0))), (Some(clock), Some("2026-12-29 00:00".into())), "{text}");
    }
}

#[test]
fn a_word_that_is_no_time_stays_one() {
    let r = Reader::new();
    for text in [
        "When may trucks unload?",
        "May I bring a guest?",
        "March to the gate",
        "Who was on camera 2?",
        "10 and 12",
        "from",
        "between and",
        "since",
        "31 february",
    ] {
        assert_eq!(r.read(text).range, None, "{text}");
    }
}

#[test]
fn two_days_apart_are_not_answered_as_one() {
    let q = Reader::new().read("How many people were in the stock room on Monday and Friday?");
    assert!(!q.rest.is_empty(), "the second day must not be left out silently");
}

#[test]
fn a_count_with_a_month_asks_for_events() {
    let r = Reader::new();
    for text in ["How many alerts this month?", "How many events in December?", "How many people came since Friday?"] {
        assert_eq!(r.read(text).route, Route::Structured, "{text}");
    }
}

#[test]
fn any_words_can_be_read() {
    let r = Reader::new();
    let words = ["from", "to", "since", "31", "february", "may", "2026", "last", "day", "before", "the", "and", "ago", "3", "week", "at", "25th", "", "friday"];
    let mut seed = 7usize;
    for _ in 0..4000 {
        let text: Vec<_> = (0..6)
            .map(|_| {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                words[(seed >> 33) % words.len()]
            })
            .collect();
        if let Some((from, to)) = r.read(&text.join(" ")).range {
            assert!(from <= to, "{text:?}");
        }
    }
    assert!(NaiveDate::from_ymd_opt(2026, 2, 31).is_none());
}

#[test]
fn people_who_waited_stayed_for_long() {
    let r = Reader::new();
    let types = |text: &str| r.read(text).event_types.unwrap_or_default().into_iter().collect::<Vec<_>>();
    assert_eq!(types("How many people waited this week?"), ["loitering", "potential_concealment"]);
    assert_eq!(types("How many people waited in the stock room today?"), ["loitering", "potential_concealment", "unauthorized_presence"]);
    assert_eq!(types("How many trucks waited today?"), ["vehicle_dwell"]);
}
