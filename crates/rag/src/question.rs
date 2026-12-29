//! What a question asks for: when, where, what, and which way leads to the answer.
//! Business words go through the glossary. Nothing here guesses.

use crate::index::{local, midnight, zone_concept};
use crate::text::{is_stop, stem};
use crate::{Config, Route};
use chrono::{Datelike, Days, Month, NaiveDate, Timelike, Weekday};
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
    /// Asks for what led to no alert
    pub quiet: bool,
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

type When = (Option<(f64, f64)>, Option<(u32, u32)>);

fn when(w: &mut Words, now: f64, tz: Tz) -> When {
    let today = local(now, tz).date_naive();
    let day = |d: NaiveDate| (midnight(d, tz), midnight(d + Days::new(1), tz));
    let hours = |d: NaiveDate, from: f64, to: f64| (midnight(d, tz) + from * 3600.0, midnight(d, tz) + to * 3600.0);
    let yesterday = today - Days::new(1);
    let monday = today - Days::new(today.weekday().num_days_from_monday().into());
    let (mut range, mut of_day) = (None, None);

    // The longest phrases first
    for (phrase, r) in [
        ("yesterday morning", hours(yesterday, 5.0, 12.0)),
        ("yesterday afternoon", hours(yesterday, 12.0, 18.0)),
        ("yesterday evening", hours(yesterday, 17.0, 24.0)),
        ("yesterday night", hours(yesterday, 18.0, 30.0)),
        ("this morning", hours(today, 5.0, 12.0)),
        ("this afternoon", hours(today, 12.0, 18.0)),
        ("this evening", hours(today, 17.0, 24.0)),
        ("last night", hours(yesterday, 18.0, 30.0)),
        ("tonight", hours(today, 18.0, 30.0)),
        ("this week", (midnight(monday, tz), midnight(monday + Days::new(7), tz))),
        ("last week", (midnight(monday - Days::new(7), tz), midnight(monday, tz))),
        ("yesterday", day(yesterday)),
        ("today", day(today)),
        ("last hour", (now - 3600.0, now)),
        ("past hour", (now - 3600.0, now)),
    ] {
        if range.is_none() && w.take(phrase).is_some() {
            range = Some(r);
        }
    }
    for i in 0..w.all.len() {
        // "last 7 days"
        if range.is_none() && matches!(w.get(i), "last" | "past") {
            let unit = match w.get(i + 2).trim_end_matches('s') {
                "minute" => 60.0,
                "hour" => 3600.0,
                "day" => 86400.0,
                "week" => 7.0 * 86400.0,
                _ => 0.0,
            };
            if let Some(n) = w.get(i + 1).parse::<f64>().ok().filter(|n| unit > 0.0 && *n > 0.0) {
                range = Some((now - n * unit, now));
                w.mark(i, 3);
            }
        }
        // "2026 12 22" (from 2026-12-22), "22 december", "december 22"
        let number = |i: usize| w.get(i).trim_end_matches("st").trim_end_matches("nd").trim_end_matches("rd").trim_end_matches("th").parse::<u32>().ok();
        let date = match (number(i), number(i + 1), number(i + 2)) {
            (Some(y), Some(m), Some(d)) if y > 1999 => NaiveDate::from_ymd_opt(y as i32, m, d).map(|d| (d, 3)),
            _ => {
                let pair = number(i).zip(month(w.get(i + 1))).or_else(|| month(w.get(i)).zip(number(i + 1)).map(|(m, d)| (d, m)));
                let year = w.get(i + 2).parse::<i32>().ok().filter(|y| *y > 1999);
                pair.and_then(|(d, m)| {
                    // Without a year it is the last time that this date was.
                    let this = NaiveDate::from_ymd_opt(year.unwrap_or(today.year()), m, d)?;
                    let date = if year.is_none() && this > today { NaiveDate::from_ymd_opt(today.year() - 1, m, d)? } else { this };
                    Some((date, if year.is_some() { 3 } else { 2 }))
                })
            }
        };
        if let Some((d, n)) = date.filter(|_| range.is_none()) {
            range = Some(day(d));
            w.mark(i, n);
        }
        // "on Tuesday", "last Tuesday"
        if let Some(wanted) = w.get(i).parse::<Weekday>().ok().filter(|_| range.is_none() && w.get(i).len() >= 3) {
            let last = i > 0 && w.get(i - 1) == "last";
            let mut back = (today.weekday().num_days_from_monday() + 7 - wanted.num_days_from_monday()) % 7;
            if back == 0 && last {
                back = 7;
            }
            let d = today - Days::new(back.into());
            range = Some(if w.get(i + 1) == "night" { hours(d, 18.0, 30.0) } else { day(d) });
            w.mark(i, if w.get(i + 1) == "night" { 2 } else { 1 });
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
        q.count = COUNT.iter().any(|p| w.take(p).is_some());
        q.quiet = QUIET.iter().any(|p| w.take(p).is_some());
        q.answered = ANSWERED.iter().find(|(p, _)| w.take(p).is_some()).map(|(_, state)| *state);
        let nearby = c.words.nearby.iter().any(|p| w.take(p).is_some());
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
        if nearby && !zones.is_empty() {
            let id = |z: &str| format!("<{}>", event_store::gates::iri("zone", z));
            zones = s.zones().map(|(z, _)| z).filter(|z| zones.iter().any(|near| graph.has(&id(near), &arv("adjacentTo"), &id(z)))).map(String::from).collect();
            q.zones = Some(zones);
        } else if !zones.is_empty() {
            q.zones = Some(zones);
        }
        q.concepts = concepts;
        q.rest = rest.into_iter().filter(|w| !is_stop(w) && w.parse::<f64>().is_err()).collect();
        // "Trucks that waited" is one kind of event.
        let vehicles = !q.labels.is_empty() && q.labels.iter().all(|l| s.glossary.is_a(l, "Vehicle"));
        if vehicles && q.event_types.is_none() && !document {
            let before = q.rest.len();
            q.rest.retain(|w| !["wait", "park", "stood"].contains(&stem(w).as_str()));
            if q.rest.len() < before {
                q.event_types = event_type("VehicleDwell").map(|t| [t].into());
            }
        }

        let narrow = q.zones.is_some() || q.cameras.is_some() || q.event_types.is_some() || !q.labels.is_empty() || q.answered.is_some() || q.quiet;
        // "Which cameras saw a truck" asks for events, "which cameras look for trucks" does not.
        let looks = q.words.iter().any(|w| ["look", "looks", "watch", "watches"].contains(&w.as_str()));
        let events = q.range.is_some() || q.clock.is_some() || q.answered.is_some() || q.quiet || !looks && (q.event_types.is_some() || !q.labels.is_empty());
        q.setup = setup && !events && !document && !s.about.is_empty();
        q.route = if !c.flags.routing {
            Route::Semantic
        } else if document || q.setup {
            Route::Document
        } else if nearby && q.zones.is_some() {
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
