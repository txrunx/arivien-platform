//! What a question asks for: when, where, what, and which way leads to the answer.
//! Business words go through the glossary. Nothing here guesses.

use crate::index::{local, midnight, zone_concept};
use crate::text::{is_stop, stem};
use crate::{Config, Route};
use chrono::{Datelike, Days, Month, Months, NaiveDate, Timelike, Weekday};
use chrono_tz::Tz;
use event_store::glossary::plain;
use event_store::semantics::Semantics;
use semantic_validator::graph::{arv, Graph};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default)]
pub struct Question {
    pub route: Route,
    pub range: Option<(f64, f64)>,
    /// Minutes of the day, for "after midnight" or "at 3am".
    pub clock: Option<(u32, u32)>,
    pub zones: Option<BTreeSet<String>>,
    pub cameras: Option<BTreeSet<String>>,
    pub labels: BTreeSet<String>,
    pub event_types: Option<BTreeSet<String>>,
    pub concepts: BTreeSet<String>,
    pub site: Option<String>,
    /// Words with a meaning that nothing above explains. The evidence must be about them.
    pub rest: Vec<String>,
    /// All words, for the search in texts.
    pub words: Vec<String>,
    pub private: bool,
    /// "How many"
    pub count: bool,
    /// "Right now": the last minutes, and a hint to the live picture
    pub now: bool,
    /// Asks for the cameras and areas themselves
    pub setup: bool,
    /// Asks for the alerts themselves: "how many alerts", "any alarms today"
    pub alerts: bool,
    /// Asks for what led to no alert
    pub quiet: bool,
    /// Asked for what is beside an area, but nobody told Arivien what is beside it
    pub no_neighbours: bool,
    /// Words about clothes and colours that nothing else explains
    pub looks: Vec<String>,
    /// A kind of area that this site does not have, as people call it
    pub no_area: Option<String>,
    /// How an event was answered, as its text says it
    pub answered: Option<&'static str>,
}

/// The last minutes count as now: an event is stored a moment after it began.
const NOW_S: f64 = 600.0;
const NOW: [&str; 6] = ["right now", "just now", "at the moment", "at this moment", "currently", "now"];
const COUNT: [&str; 3] = ["how many", "number of", "count"];
const QUIET: [&str; 9] =
    ["suppressed", "ignored", "not reported", "gave no alert", "led to no alert", "without an alert", "without alert", "filtered out", "no alert"];
const ANSWERED: [(&str, &str); 18] = [
    ("false alarms", "answered as a false alarm"),
    ("false alarm", "answered as a false alarm"),
    ("false alerts", "answered as a false alarm"),
    ("false alert", "answered as a false alarm"),
    ("real alarms", "confirmed as real"),
    ("real alarm", "confirmed as real"),
    ("real alerts", "confirmed as real"),
    ("real alert", "confirmed as real"),
    ("confirmed", "confirmed as real"),
    ("were real", "confirmed as real"),
    ("was real", "confirmed as real"),
    ("are real", "confirmed as real"),
    ("waiting for an answer", "waits for an answer"),
    ("wait for an answer", "waits for an answer"),
    ("need an answer", "waits for an answer"),
    ("not answered", "waits for an answer"),
    ("unanswered", "waits for an answer"),
    ("open alerts", "waits for an answer"),
];

/// Every event that is kept for questions was an alert.
const ALERTS: [&str; 10] = ["alert", "alerts", "alarm", "alarms", "incident", "incidents", "notification", "notifications", "event", "events"];
/// Says nothing more about them: "how many alerts did we get so far"
const GOT: [&str; 15] =
    ["get", "got", "getting", "receive", "received", "far", "so", "new", "stored", "sent", "raised", "triggered", "reported", "occurred", "exist"];

struct Words {
    all: Vec<String>,
    used: Vec<bool>,
}

impl Words {
    /// Where these words stand next to each other, not used yet.
    fn find(&self, phrase: &str) -> Option<usize> {
        let p: Vec<&str> = phrase.split(' ').collect();
        (0..(self.all.len() + 1).saturating_sub(p.len())).find(|&i| (0..p.len()).all(|k| self.all[i + k] == p[k] && !self.used[i + k]))
    }

    fn take(&mut self, phrase: &str) -> Option<usize> {
        let at = self.find(phrase)?;
        self.mark(at, phrase.split(' ').count());
        Some(at)
    }

    fn mark(&mut self, at: usize, n: usize) {
        self.used[at..at + n].iter_mut().for_each(|u| *u = true);
    }

    fn get(&self, i: usize) -> &str {
        self.all.get(i).map_or("", String::as_str)
    }
}

/// "May I", "may enter", "can drivers unload": asks for a rule and not for what happened.
/// "In may", "5 may", "may 2026" is the month and "may have been" a guess.
fn asks_permission(w: &Words) -> bool {
    let number = |i: usize| w.get(i).starts_with(|c: char| c.is_ascii_digit());
    let may = (0..w.all.len()).any(|i| {
        let before = i.checked_sub(1).map_or("", |b| w.get(b));
        w.get(i) == "may"
            && !["", "have", "and", "or", "to"].contains(&w.get(i + 1))
            && !number(i + 1)
            && !LINKS.contains(&before)
            && before.parse::<f64>().is_err()
            && !matches!(before, "last" | "this" | "next")
            && !before.ends_with("th")
    });
    let does = |list: &[&str]| w.all.iter().any(|x| list.contains(&x.as_str()));
    let begins = matches!((w.get(0), w.get(1)), ("can" | "could" | "must" | "should" | "shall", next) if !matches!(next, "you" | "be"))
        || w.find("is it ok").or(w.find("is it okay")).or(w.find("is it fine")).is_some();
    may || begins
        && does(&["enter", "unload", "load", "park", "stay", "work", "go", "come", "open", "use", "leave", "smoke", "bring"])
        && !does(&["see", "show", "find", "tell", "did", "was", "were", "have"])
}

/// "3am", "3 am", "15:00", "15" -> minutes of the day, and how many words that took.
fn clock(w: &Words, i: usize) -> Option<(u32, usize)> {
    let (word, next) = (w.get(i), w.get(i + 1));
    match word {
        "midnight" => return Some((0, 1)),
        "noon" => return Some((720, 1)),
        _ => {}
    }
    let (number, half, n) = if let Some(x) = word.strip_suffix("am") {
        (x, Some(0), 1)
    } else if let Some(x) = word.strip_suffix("pm") {
        (x, Some(12), 1)
    } else {
        match next {
            "am" => (word, Some(0), 2),
            "pm" => (word, Some(12), 2),
            "o'clock" => (word, None, 2),
            _ => (word, None, 1),
        }
    };
    let (h, m) = number.split_once(':').unwrap_or((number, "0"));
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    let h = half.map_or(h, |add| h % 12 + add);
    (h < 24 && m < 60).then_some((h * 60 + m, n))
}

fn month(word: &str) -> Option<u32> {
    (word.len() >= 3).then(|| word.parse::<Month>().ok()).flatten().map(|m| m.number_from_month())
}

const LINKS: [&str; 17] =
    ["in", "during", "of", "for", "since", "until", "till", "before", "after", "from", "to", "through", "and", "between", "or", "the", "month"];
const TO: [&str; 5] = ["to", "until", "till", "through", "and"];

fn small_number(word: &str) -> Option<f64> {
    let names = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    if matches!(word, "a" | "an") {
        return Some(1.0);
    }
    names.iter().position(|n| *n == word).map(|n| n as f64 + 1.0).or_else(|| word.parse().ok()).filter(|n| *n > 0.0 && *n < 10_000.0)
}

/// "25", "25th"
fn day_number(word: &str) -> Option<u32> {
    let word = ["st", "nd", "rd", "th"].iter().find_map(|e| word.strip_suffix(e)).unwrap_or(word);
    word.parse().ok().filter(|n| (1..=31).contains(n))
}

/// A date as it was said: perhaps without a year.
#[derive(Clone, Copy)]
struct Said {
    year: Option<i32>,
    month: u32,
    day: u32,
}

/// The days of the site, seen from now. A span is (from, to, how many words said it).
struct Calendar {
    now: f64,
    today: NaiveDate,
    tz: Tz,
}

type Span = (f64, f64, usize);

impl Calendar {
    fn days(&self, from: NaiveDate, to: NaiveDate, n: usize) -> Span {
        (midnight(from, self.tz), midnight(to, self.tz), n)
    }

    fn date(&self, t: f64) -> NaiveDate {
        local(t, self.tz).date_naive()
    }

    fn whole_month(&self, year: i32, month: u32, n: usize) -> Option<Span> {
        let from = NaiveDate::from_ymd_opt(year, month, 1)?;
        Some(self.days(from, from + Months::new(1), n))
    }

    /// Without a year it is the last time that this date was.
    fn when(&self, s: Said) -> Option<NaiveDate> {
        let this = |y| NaiveDate::from_ymd_opt(y, s.month, s.day);
        match s.year {
            Some(y) => this(y),
            // The last 29 February can be some years ago.
            None => (0..8).filter_map(|back| this(self.today.year() - back)).find(|d| *d <= self.today),
        }
    }

    /// "2026 12 22" (from 2026-12-22), "22 december 2026", "22nd of december", "december 22"
    fn said(&self, w: &Words, i: usize) -> Option<(Said, usize)> {
        let year = |i: usize| w.get(i).parse::<i32>().ok().filter(|y| (2000..2100).contains(y));
        if let (Some(y), Some(month), Some(day)) = (year(i), day_number(w.get(i + 1)), day_number(w.get(i + 2))) {
            return Some((Said { year: Some(y), month, day }, 3));
        }
        let (day, month, n) = if let Some(day) = day_number(w.get(i)) {
            let of = usize::from(w.get(i + 1) == "of");
            (day, month(w.get(i + 1 + of))?, 2 + of)
        } else {
            (day_number(w.get(i + 1))?, month(w.get(i))?, 2)
        };
        let year = year(i + n);
        Some((Said { year, month, day }, n + usize::from(year.is_some())))
    }

    /// One period that begins at this word: a day, a part of it, a week, a month, the last hours.
    fn period(&self, w: &Words, i: usize) -> Option<Span> {
        let (word, next) = (w.get(i), w.get(i + 1));
        let day = Days::new(1);
        let monday = self.today - Days::new(self.today.weekday().num_days_from_monday().into());
        if word == "day" && next == "before" {
            let (from, _, n) = self.period(w, i + 2)?;
            return Some(self.days(self.date(from) - day, self.date(from), n + 2));
        }
        if let (Some(count), unit, true) = (small_number(word), next.trim_end_matches('s'), w.get(i + 2) == "ago") {
            let count = count as u64;
            return match unit {
                "hour" => Some((self.now - (count + 1) as f64 * 3600.0, self.now - count as f64 * 3600.0, 3)),
                "day" => Some(self.today - Days::new(count)).map(|d| self.days(d, d + day, 3)),
                "week" => Some(self.today - Days::new(count * 7)).map(|d| self.days(d, d + day, 3)),
                _ => None,
            };
        }
        let last = matches!(word, "last" | "past" | "previous");
        if last {
            let unit = |u: &str| match u.trim_end_matches('s') {
                "minute" => 60.0,
                "hour" => 3600.0,
                "day" => 86400.0,
                "week" => 7.0 * 86400.0,
                "month" => 30.0 * 86400.0,
                "year" => 365.0 * 86400.0,
                _ => 0.0,
            };
            // "last 7 days", "past two weeks"
            if let Some(n) = small_number(next).filter(|_| unit(w.get(i + 2)) > 0.0) {
                return Some((self.now - n * unit(w.get(i + 2)), self.now, 3));
            }
            // "the past week" are seven days, "last week" is the one that ended on Sunday.
            if unit(next) > 0.0 && (word == "past" || matches!(next, "hour" | "minute")) {
                return Some((self.now - unit(next), self.now, 2));
            }
        }
        if last || word == "this" {
            let back = u32::from(last);
            let found = match next {
                "week" => Some((monday - Days::new(7 * u64::from(back)), monday + Days::new(7) - Days::new(7 * u64::from(back)))),
                "month" => self.today.with_day(1).map(|d| (d - Months::new(back), d + Months::new(1) - Months::new(back))),
                "year" => self.today.with_ordinal(1).map(|d| (d - Months::new(12 * back), d + Months::new(12) - Months::new(12 * back))),
                "weekend" => self.weekend(last).map(|d| (d, d + Days::new(2))),
                _ => None,
            };
            if let Some((from, to)) = found {
                return Some(self.days(from, to, 2));
            }
            if let Some(m) = month(next) {
                let mut year = self.today.year() - i32::from(m > self.today.month());
                if last && m == self.today.month() {
                    year -= 1;
                }
                return self.whole_month(year, m, 2);
            }
        }
        if word == "weekend" {
            return self.weekend(false).map(|d| self.days(d, d + Days::new(2), 1));
        }
        let (date, n) = match (word, next) {
            ("tonight", _) => return self.part(self.today, "night", 1),
            ("this", part) => return self.part(self.today, part, 2),
            ("last", "night" | "evening") => return self.part(self.today - day, next, 2),
            ("today", _) => (self.today, 1),
            ("yesterday", _) => (self.today - day, 1),
            _ => match self.said(w, i) {
                Some((said, n)) => (self.when(said)?, n),
                None => return self.weekday(w, i).or_else(|| self.month_or_year(w, i)),
            },
        };
        // "yesterday evening", "22 december in the morning" stays the whole day
        self.part(date, w.get(i + n), n + 1).or_else(|| Some(self.days(date, date + day, n)))
    }

    fn part(&self, d: NaiveDate, part: &str, n: usize) -> Option<Span> {
        let (from, to) = match part {
            "morning" => (5.0, 12.0),
            "afternoon" => (12.0, 18.0),
            "evening" => (17.0, 24.0),
            "night" => (18.0, 30.0),
            _ => return None,
        };
        let start = midnight(d, self.tz);
        Some((start + from * 3600.0, start + to * 3600.0, n))
    }

    /// The Saturday of the weekend that is now or was last.
    fn weekend(&self, before: bool) -> Option<NaiveDate> {
        let since_saturday = (self.today.weekday().num_days_from_monday() + 2) % 7;
        let on_now = since_saturday < 2;
        Some(self.today - Days::new(u64::from(since_saturday) + if before && on_now { 7 } else { 0 }))
    }

    /// "tuesday", "last tuesday", "friday night"
    fn weekday(&self, w: &Words, i: usize) -> Option<Span> {
        let last = usize::from(w.get(i) == "last");
        let wanted = w.get(i + last).parse::<Weekday>().ok().filter(|_| w.get(i + last).len() >= 3)?;
        let mut back = (self.today.weekday().num_days_from_monday() + 7 - wanted.num_days_from_monday()) % 7;
        if back == 0 && last > 0 {
            back = 7;
        }
        let d = self.today - Days::new(back.into());
        self.part(d, w.get(i + last + 1), last + 2).or_else(|| Some(self.days(d, d + Days::new(1), last + 1)))
    }

    /// "december 2026", "in december", "in 2026". "May" alone is mostly another word.
    fn month_or_year(&self, w: &Words, i: usize) -> Option<Span> {
        let year = |i: usize| w.get(i).parse::<i32>().ok().filter(|y| (2000..2100).contains(y));
        let linked = i > 0 && LINKS.contains(&w.get(i - 1));
        if let Some(m) = month(w.get(i)) {
            return match year(i + 1) {
                Some(y) => self.whole_month(y, m, 2),
                None if linked => self.whole_month(self.today.year() - i32::from(m > self.today.month()), m, 1),
                None => None,
            };
        }
        let y = year(i).filter(|_| linked)?;
        Some(self.days(NaiveDate::from_ymd_opt(y, 1, 1)?, NaiveDate::from_ymd_opt(y + 1, 1, 1)?, 1))
    }

    /// "from 25 to 27 december", "monday to wednesday", "between 24 december and today",
    /// "25-27 december", "saturday and sunday". `i` is the first word.
    fn between(&self, w: &Words, i: usize) -> Option<Span> {
        let lead = usize::from(matches!(w.get(i), "from" | "between"));
        let the = |k: usize| k + usize::from(w.get(k) == "the");
        let a = the(i + lead);
        let joined = |k: usize| TO.contains(&w.get(k)).then(|| the(k + 1));
        let full = |s: Said, y: i32| NaiveDate::from_ymd_opt(y, s.month, s.day);
        let dates = |first: Said, last: Said| {
            let year = first.year.or(last.year);
            let mut y = year.unwrap_or(self.today.year());
            if first.year.is_none() && last.year.is_some() && (first.month, first.day) > (last.month, last.day) {
                y -= 1;
            }
            if year.is_none() && full(first, y)? > self.today {
                y -= 1;
            }
            let from = full(first, y)?;
            let to = match last.year {
                Some(z) => full(last, z)?,
                None => full(last, y).filter(|d| *d >= from).or_else(|| full(last, y + 1))?,
            };
            (from <= to).then(|| (from, to + Days::new(1)))
        };
        let first = self.said(w, a);
        let found = if let Some((first, n)) = first {
            // "25 december to 2 january", "december 25 to 27", "december 25-27"
            let b = joined(a + n);
            match b.and_then(|b| self.said(w, b).map(|(s, m)| (s, b + m))) {
                Some((last, end)) => dates(first, last).map(|d| (d, end)),
                None => {
                    let k = b.unwrap_or(a + n);
                    let before_day = month(w.get(a)).is_some();
                    let day = day_number(w.get(k)).filter(|d| before_day && *d > first.day);
                    day.and_then(|day| dates(first, Said { day, ..first })).map(|d| (d, k + 1))
                }
            }
        } else if let Some(day) = day_number(w.get(a)) {
            // "25 to 27 december". Without a word between: only after "from" or at the begin.
            let near = lead > 0 || i == 0 || LINKS.contains(&w.get(i - 1)) || w.get(i - 1) == "on";
            let b = joined(a + 1).or_else(|| near.then_some(a + 1));
            b.and_then(|b| self.said(w, b).map(|(s, m)| (s, b + m)))
                .filter(|(last, _)| day < last.day)
                .and_then(|(last, end)| dates(Said { day, ..last }, last).map(|d| (d, end)))
        } else {
            None
        };
        if let Some(((from, to), end)) = found {
            return Some(self.days(from, to, end - i));
        }
        let (mut from, first_end, n) = self.period(w, a)?;
        let word = w.get(a + n);
        let b = if word == "or" { the(a + n + 1) } else { joined(a + n)? };
        let (last_from, to, m) = self.period(w, b)?;
        let words = b + m - i;
        if matches!(word, "and" | "or") && w.get(i) != "between" {
            // Two days next to each other are one span, "monday and friday" are not.
            return match (first_end == last_from, to == from) {
                (true, _) => Some((from, to, words)),
                (_, true) => Some((last_from, first_end, words)),
                _ => None,
            };
        }
        if from > last_from && w.get(a).parse::<Weekday>().is_ok() {
            from = midnight(self.date(from) - Days::new(7), self.tz);
        }
        (from < to).then_some((from, to, words))
    }

    /// "since friday", "since 3pm yesterday", "before 25 december", "until monday"
    fn open(&self, w: &Words, i: usize) -> Option<Span> {
        let word = w.get(i);
        if !matches!(word, "since" | "after" | "before" | "until" | "till") {
            return None;
        }
        let a = i + 1 + usize::from(w.get(i + 1) == "the");
        // An exact moment: the hour before the day, or behind it
        let hour_first = clock(w, a).and_then(|(m, n)| {
            let b = a + n + usize::from(w.get(a + n) == "on");
            self.period(w, b).map(|(from, _, k)| (from + f64::from(m) * 60.0, b + k - i))
        });
        let moment = hour_first.or_else(|| {
            let (from, to, n) = self.period(w, a).filter(|(from, to, _)| to - from > 82_000.0 && to - from < 91_000.0)?;
            let at = usize::from(w.get(a + n) == "at");
            // "25 december 10" could be anything: only "10:00", "10am" or "at 10"
            let clear = at == 1 || w.get(a + n).contains(':') || w.get(a + n).ends_with('m') || matches!(w.get(a + n + 1), "am" | "pm");
            let (m, k) = clock(w, a + n + at).filter(|_| clear && from < to)?;
            Some((from + f64::from(m) * 60.0, a + n + at + k - i))
        });
        let (from, to, n) = match moment {
            Some((t, n)) => (t, t, n),
            None => match self.period(w, a) {
                Some((from, to, n)) => (from, to, a + n - i),
                // "since 3 days"
                None => {
                    let n = small_number(w.get(a)).filter(|_| word == "since")?;
                    let unit = match w.get(a + 1).trim_end_matches('s') {
                        "hour" => 3600.0,
                        "day" => 86400.0,
                        "week" => 7.0 * 86400.0,
                        _ => return None,
                    };
                    (self.now - n * unit, self.now, a + 2 - i)
                }
            },
        };
        match word {
            "since" => (from <= self.now).then_some((from, self.now, n)),
            "after" => Some((to, self.now.max(to), n)),
            "before" => Some((0.0, from, n)),
            _ => Some((0.0, to, n)),
        }
    }
}

type When = (Option<(f64, f64)>, Option<(u32, u32)>);

fn when(w: &mut Words, now: f64, tz: Tz) -> When {
    let c = Calendar { now, today: local(now, tz).date_naive(), tz };
    let (mut range, mut of_day) = (None, None);
    for i in 0..w.all.len() {
        let free = |n: usize| w.used[i..(i + n).min(w.all.len())].iter().all(|u| !u);
        if let Some((from, to, n)) = [c.open(w, i), c.between(w, i), c.period(w, i)].into_iter().flatten().find(|s| free(s.2)) {
            range = Some((from, to));
            w.mark(i, n);
            break;
        }
    }
    for i in 0..w.all.len() {
        if of_day.is_some() || w.used[i] {
            continue;
        }
        let (word, at) = (w.get(i).to_string(), clock(w, i + 1));
        let found = match (word.as_str(), at) {
            ("at" | "around", Some((t, n))) if t == 0 && w.get(i + 1) == "midnight" => Some((1410, 30, n)),
            ("at", Some((t, n))) => Some((t, t + 60, n)),
            ("around", Some((t, n))) => Some(((t + 1410) % 1440, t + 30, n)),
            ("after" | "since", Some((t, n))) => Some((t, if t < 360 { 360 } else { 1440 }, n)),
            ("before", Some((t, n))) => Some((if t > 720 { 720 } else { 0 }, t, n)),
            ("between" | "from", Some((t, n))) => clock(w, i + 2 + n).filter(|_| matches!(w.get(i + 1 + n), "and" | "to")).map(|(to, m)| (t, to, n + 1 + m)),
            _ => None,
        };
        if let Some((from, to, n)) = found {
            of_day = Some((from, to));
            w.mark(i, n + 1);
        }
    }
    (range, of_day)
}

/// Is this moment inside the hours? 22:00 to 06:00 is possible.
pub fn within(t: f64, (from, to): (u32, u32), tz: Tz) -> bool {
    let at = local(t, tz);
    let m = at.hour() * 60 + at.minute();
    if from < to {
        m >= from && m < to
    } else {
        m >= from || m < to
    }
}

impl Question {
    pub fn read(text: &str, now: f64, s: &Semantics, graph: &Graph, cameras: &[String], c: &Config) -> Self {
        let all: Vec<String> = plain(text).split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
        let mut w = Words { used: vec![false; all.len()], all };
        let mut q = Question { words: w.all.clone(), ..Default::default() };
        let any = |w: &Words, list: &[String]| list.iter().any(|p| w.find(p).is_some());
        q.private = any(&w, &c.words.private);
        let (document, summary, setup) = (any(&w, &c.words.document), any(&w, &c.words.summary), any(&w, &c.words.setup));
        let document = document || asks_permission(&w);
        q.count = COUNT.iter().any(|p| w.take(p).is_some());
        q.quiet = QUIET.iter().any(|p| w.take(p).is_some());
        q.answered = ANSWERED.iter().find(|(p, _)| w.take(p).is_some()).map(|(_, state)| *state);
        let nearby = c.words.nearby.iter().find(|p| w.take(p).is_some());
        // "Near the gate" means the gate too, "next to the gate" does not.
        let beside = nearby.is_some_and(|p| ["next to", "beside", "adjacent"].contains(&p.as_str()));
        for p in c.words.summary.iter().chain(["look like".into(), "looked like".into()].iter()) {
            w.take(p);
        }

        // Another site: "at site berlin", "the berlin site"
        for i in 0..w.all.len() {
            let ours = ["the", "this", "our", "my", "whole", "entire", "on", "of", "at", "in", "from", ""];
            let name =
                |k: usize| Some(w.get(k).to_string()).filter(|n| !n.is_empty() && !ours.contains(&n.as_str()) && !is_stop(n) && n.parse::<Weekday>().is_err());
            if matches!(w.get(i), "site" | "branch") {
                let (after, before) = (name(i + 1), i.checked_sub(1).and_then(name));
                let after = after.filter(|a| {
                    i > 0 && matches!(w.get(i - 1), "at" | "from" | "in" | "of" | "to" | "for") && !["yesterday", "today", "tonight"].contains(&a.as_str())
                });
                let at = if after.is_some() { i } else { i.saturating_sub(1) };
                if let Some(site) = after.or(before) {
                    q.site = Some(site);
                    w.mark(at, 2);
                    break;
                }
            }
        }
        (q.range, q.clock) = when(&mut w, now, s.timezone());
        if q.range.is_none() && NOW.iter().any(|p| w.take(p).is_some()) {
            (q.now, q.range) = (true, Some((now - NOW_S, now)));
        }

        for camera in cameras {
            let name = plain(&camera.replace('_', " "));
            // The name that people gave it. Alone it counts too, when no area has the same.
            let called = plain(s.about.cameras.iter().find(|c| c.id == *camera).map_or("", |c| c.name.as_str()));
            let mut named = [&name, &called].into_iter().filter(|n| !n.is_empty()).flat_map(|n| [format!("camera {n}"), format!("{n} camera")]);
            let area = s.about.areas().any(|(_, a)| plain(&a.name) == called) || s.zones().any(|(z, _)| z.replace('_', " ") == called);
            let alone = |w: &mut Words| (!called.is_empty() && !area && s.glossary.resolve(&called).is_none()).then(|| w.take(&called)).flatten();
            if named.find_map(|n| w.take(&n)).or_else(|| alone(&mut w)).is_some() {
                q.cameras.get_or_insert_default().insert(camera.clone());
            }
        }
        let mut zones: BTreeSet<String> = BTreeSet::new();
        for (zone, _) in s.zones() {
            let name = plain(&zone.replace('_', " "));
            // "after hours" is a zone and a time. The word "zone" behind it decides.
            let hit = w
                .take(&format!("{name} zone"))
                .or_else(|| w.take(&format!("{name} area")))
                .or_else(|| s.glossary.resolve(&name).is_none().then(|| w.take(&name)).flatten());
            // People may have given it another name later.
            let called = plain(s.about.areas().find(|(_, a)| a.id == zone).map_or("", |(_, a)| a.name.as_str()));
            let hit = hit.or_else(|| {
                let alone = |w: &mut Words| s.glossary.resolve(&called).is_none().then(|| w.take(&called)).flatten();
                (!called.is_empty() && called != name)
                    .then(|| w.take(&format!("{called} zone")).or_else(|| w.take(&format!("{called} area"))).or_else(|| alone(&mut w)))
                    .flatten()
            });
            if hit.is_some() {
                zones.insert(zone.into());
            }
        }

        // Words of the glossary, longest first
        let free = (0..w.all.len()).filter(|i| !w.used[*i]).map(|i| w.all[i].clone()).collect::<Vec<_>>().join(" ");
        let (concepts, rest) = s.glossary.read(&free);
        let mut wide: BTreeSet<String> = BTreeSet::new();
        for concept in &concepts {
            let class = if concept == "AfterHours" { "RestrictedZone" } else { concept.as_str() };
            let of_class: Vec<_> = s.zones().filter(|(_, c)| zone_concept(c) == class).map(|(z, _)| z.to_string()).collect();
            if !of_class.is_empty() {
                wide.extend(of_class);
            } else if class.ends_with("Zone") {
                // Not a thing that a camera can see: this place has no such area.
                q.no_area = s.glossary.labels(class).first().cloned();
            } else if let Some(t) = event_type(concept) {
                q.event_types.get_or_insert_default().insert(t);
            } else {
                q.labels.insert(concept.clone());
            }
        }
        // "anyone" says little when the question also names a thing.
        if q.labels.len() > 1 {
            q.labels.remove("Person");
        }
        if zones.is_empty() {
            zones = wide;
        }
        if !zones.is_empty() || q.cameras.is_some() {
            q.no_area = None;
        }
        if nearby.is_some() && !zones.is_empty() {
            let id = |z: &str| format!("<{}>", event_store::gates::iri("zone", z));
            let around: BTreeSet<String> =
                s.zones().map(|(z, _)| z).filter(|z| zones.iter().any(|near| graph.has(&id(near), &arv("adjacentTo"), &id(z)))).map(String::from).collect();
            q.no_neighbours = beside && around.is_empty();
            q.zones = Some(if beside && !around.is_empty() { around } else { &zones | &around });
        } else if !zones.is_empty() {
            q.zones = Some(zones);
        }
        q.concepts = concepts;
        q.rest = rest.into_iter().filter(|w| !is_stop(w) && w != "may" && w.parse::<f64>().is_err()).collect();
        q.looks = q.rest.iter().filter(|w| c.words.looks.iter().any(|l| stem(l) == stem(w))).cloned().collect();
        // "How many people came in" means everybody, also those who came in where nobody may be.
        for (came, thing) in [("PersonEntered", "Person"), ("VehicleEntered", "Vehicle")] {
            let only = event_type(came).map(|t| BTreeSet::from([t]));
            if only.is_some() && q.event_types == only && !document {
                q.event_types = None;
                q.labels.insert(thing.into());
            }
        }
        q.alerts = !document && !setup && !q.quiet && q.words.iter().any(|w| ALERTS.contains(&w.as_str()));
        if q.alerts {
            q.rest.retain(|w| !ALERTS.contains(&w.as_str()) && !GOT.contains(&w.as_str()));
            // "How many alerts are waiting", and not "how many trucks are waiting"
            let open = |w: &String| ["waiting", "wait", "open", "pending", "left"].contains(&w.as_str());
            if q.answered.is_none() && q.labels.is_empty() && q.rest.iter().any(open) {
                q.rest.retain(|w| !open(w));
                q.answered = Some("waits for an answer");
            }
        }
        // "Trucks that waited" is one kind of event.
        let vehicles = !q.labels.is_empty() && q.labels.iter().all(|l| s.glossary.is_a(l, "Vehicle"));
        if vehicles && q.event_types.is_none() && !document {
            let before = q.rest.len();
            q.rest.retain(|w| !["wait", "park", "stood"].contains(&stem(w).as_str()));
            if q.rest.len() < before {
                q.event_types = event_type("VehicleDwell").map(|t| [t].into());
            }
        }
        // "People who waited" stayed for long. In a closed area each stay counts, so that nobody
        // who was there is left out.
        let people = !q.labels.is_empty() && q.labels.iter().all(|l| l == "Person");
        if people && q.event_types.is_none() && !document {
            let before = q.rest.len();
            q.rest.retain(|w| !["wait", "stood", "stay"].contains(&stem(w).as_str()));
            if q.rest.len() < before {
                let closed = q.zones.is_some().then_some("UnauthorizedPresence");
                q.event_types = Some(["Loitering", "PotentialConcealment"].into_iter().chain(closed).filter_map(event_type).collect());
            }
        }

        let narrow = q.zones.is_some()
            || q.cameras.is_some()
            || q.event_types.is_some()
            || !q.labels.is_empty()
            || q.answered.is_some()
            || q.quiet
            || q.alerts && q.rest.is_empty()
            || q.no_area.is_some();
        // "Which cameras saw a truck" asks for events, "which cameras look for trucks" does not.
        let looks = q.words.iter().any(|w| ["look", "looks", "watch", "watches"].contains(&w.as_str()));
        let events = q.range.is_some() || q.clock.is_some() || q.answered.is_some() || q.quiet || !looks && (q.event_types.is_some() || !q.labels.is_empty());
        q.setup = setup && !events && !document;
        q.route = if !c.flags.routing {
            Route::Semantic
        } else if document || q.setup {
            Route::Document
        } else if nearby.is_some() && q.zones.is_some() {
            Route::Graph
        } else if summary && !narrow && q.clock.is_none() && c.flags.summaries {
            Route::Summary
        } else if narrow || q.range.is_some() || q.clock.is_some() {
            Route::Structured
        } else {
            Route::Semantic
        };
        q
    }

    /// Stems of everything the question is about.
    pub fn terms(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        self.words.iter().filter(|w| !is_stop(w)).map(|w| stem(w)).filter(|s| seen.insert(s.clone())).collect()
    }
}

fn event_type(concept: &str) -> Option<String> {
    let known =
        ["UnauthorizedPresence", "PotentialConcealment", "Loitering", "VehicleDwell", "PersonEntered", "VehicleEntered", "ObjectEntered", "PersonPresence"];
    known.contains(&concept).then(|| {
        let mut out = String::new();
        for c in concept.chars() {
            if c.is_uppercase() && !out.is_empty() {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        }
        out
    })
}
