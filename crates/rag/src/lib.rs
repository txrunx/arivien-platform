//! Ask your cameras. A question finds stored events, summaries and site documents, and
//! the answer quotes them with their references. Without a source there is no answer.

pub mod eval;
pub mod index;
pub mod model;
pub mod question;
pub mod text;

use chrono::{DateTime, Utc};
use event_store::semantics::Semantics;
use index::{local, midnight, Chunk, Filter, Index};
use question::{within, Question};
use semantic_validator::graph::Graph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Instant;
use text::{cosine, distance, stem, stems, tokens, Embedder};

#[derive(Clone, Debug, Deserialize)]
pub struct RagQuery {
    pub text: String,
    #[serde(default)]
    pub filters: RagFilters,
    /// Can only make the budget of retrievers.yaml smaller.
    pub budget: Option<RagBudget>,
    /// The trace this question belongs to. Without it a new one begins.
    #[serde(default)]
    pub trace_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RagFilters {
    pub camera: Option<String>,
    pub zone: Option<String>,
    pub time_range: Option<(DateTime<Utc>, DateTime<Utc>)>,
    pub label: Option<String>,
    pub site: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RagBudget {
    pub top_k: usize,
    pub max_rerank: usize,
    pub max_context_tokens: usize,
    pub max_loops: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CitationKind {
    Event,
    /// What a local model said about a blurred picture. It can be wrong.
    Clip,
    Document,
    Summary,
}

#[derive(Clone, Debug, Serialize)]
pub struct RagCitation {
    pub kind: CitationKind,
    pub ref_id: String,
    pub snippet: String,
    pub score: f32,
}

#[derive(Clone, Debug, Serialize)]
pub struct RagAnswer {
    pub answer: String,
    pub citations: Vec<RagCitation>,
    pub route: Route,
    pub abstained: bool,
    /// Why there is no answer: nothing_found, not_covered, looks, private, other_site, scope_unavailable
    pub reason: Option<&'static str>,
    pub budget_used: RagBudget,
    /// Only when a language model of this site helped
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_model: Option<model::Written>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    /// Filters over the stored events.
    Structured,
    /// The site graph finds the zones, then filters.
    Graph,
    Summary,
    Document,
    /// Words and vectors over everything.
    #[default]
    Semantic,
    /// Stopped before any search.
    Refused,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flags {
    pub routing: bool,
    pub hybrid: bool,
    pub multi_query: bool,
    pub rag_fusion: bool,
    pub multi_representation: bool,
    pub summaries: bool,
    pub rerank: bool,
    pub self_correction: bool,
    decomposition: bool,
    step_back: bool,
    hyde: bool,
    token_level: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteWords {
    pub document: Vec<String>,
    pub summary: Vec<String>,
    pub nearby: Vec<String>,
    pub private: Vec<String>,
    /// Ask for the cameras and areas themselves, not for what they saw.
    #[serde(default)]
    pub setup: Vec<String>,
    /// Clothes, colours and how somebody looks. That is not stored.
    #[serde(default)]
    pub looks: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: String,
    pub budget: RagBudget,
    pub min_relevance: f32,
    pub flags: Flags,
    pub words: RouteWords,
    #[serde(skip)]
    pub sentences: BTreeMap<String, String>,
}

impl Config {
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, String> {
        fn read<T: serde::de::DeserializeOwned>(file: &Path) -> Result<T, String> {
            let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
            serde_yaml::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))
        }
        let dir = dir.as_ref();
        let mut c: Config = read(&dir.join("retrievers.yaml"))?;
        c.sentences = read(&dir.join("prompts/answers.yaml"))?;
        let f = &c.flags;
        if f.decomposition || f.step_back || f.hyde || f.token_level {
            return Err("retrievers.yaml: decomposition, step_back, hyde and token_level are not built".into());
        }
        let b = c.budget;
        if b.top_k == 0 || b.max_rerank < b.top_k || b.max_context_tokens == 0 || !(1..=5).contains(&b.max_loops) || !(0.0..=1.0).contains(&c.min_relevance) {
            return Err("retrievers.yaml: a budget makes no sense".into());
        }
        match [
            "nothing_found",
            "not_covered",
            "private",
            "other_site",
            "scope_unavailable",
            "proves_nothing",
            "now",
            "called_car",
            "read_as",
            "no_neighbours",
            "looks",
            "no_area",
        ]
        .iter()
        .find(|k| !c.sentences.contains_key(**k))
        {
            Some(k) => Err(format!("answers.yaml: {k} is missing")),
            None => Ok(c),
        }
    }

    fn sentence(&self, reason: &str, words: &[String]) -> String {
        self.sentences.get(reason).cloned().unwrap_or_default().replace("{words}", &words.join(", "))
    }
}

/// May this question search this site? (own site, requested site, corpora)
pub type Scope<'a> = dyn Fn(&str, &str, &[&str]) -> Result<bool, String> + 'a;

pub struct Engine<'a> {
    pub index: &'a Index,
    pub semantics: &'a Semantics,
    pub graph: &'a Graph,
    pub config: &'a Config,
    pub embedder: &'a dyn Embedder,
}

struct Found {
    evidence: Vec<(f32, Chunk)>,
    total: usize,
    compared: usize,
    /// Words of the question that no evidence is about.
    missing: Vec<String>,
}

impl Engine<'_> {
    pub fn ask(&self, query: &RagQuery, now: f64, scope: &Scope) -> Result<RagAnswer, String> {
        let limit = self.budget(query.budget);
        // A new camera can be asked about before it has seen anything.
        let mut cameras: BTreeSet<String> = self.index.cameras().into_iter().collect();
        cameras.extend(self.semantics.about.cameras.iter().map(|c| c.id.clone()));
        let cameras: Vec<String> = cameras.into_iter().collect();
        let read = |text: &str| Question::read(text, now, self.semantics, self.graph, &cameras, self.config);
        let mut q = read(&query.text);
        let mut used = RagBudget { max_loops: 0, ..Default::default() };
        let own = self.semantics.site();
        let abstain = |route, reason: &'static str, words: &[String], used| RagAnswer {
            answer: self.config.sentence(reason, words),
            citations: vec![],
            route,
            abstained: true,
            reason: Some(reason),
            budget_used: used,
            by_model: None,
        };
        if q.private {
            return Ok(abstain(Route::Refused, "private", &[], used));
        }
        let wanted = query.filters.site.clone().or(q.site.clone()).unwrap_or_else(|| own.into());
        match scope(own, &wanted, corpora(q.route)) {
            Ok(true) => {}
            Ok(false) => return Ok(abstain(Route::Refused, "other_site", &[], used)),
            Err(_) => return Ok(abstain(Route::Refused, "scope_unavailable", &[], used)),
        }
        if q.quiet && q.route != Route::Document {
            return self.quiet(&q, &query.filters, limit).map_err(|e| e.to_string());
        }
        let mut found;
        let mut read_as = vec![];
        let for_rules = q.route == Route::Document;
        loop {
            used.max_loops += 1;
            let started = Instant::now();
            found = self.search(&q, &query.filters, limit).map_err(|e| e.to_string())?;
            event_store::telemetry::observe("rag_retrieval_latency_ms", started.elapsed().as_secs_f64() * 1000.0);
            used.max_rerank += found.compared;
            if !found.evidence.is_empty() || used.max_loops >= limit.max_loops || !self.config.flags.self_correction {
                break;
            }
            // Nothing relevant: perhaps a typing mistake, or the answer is in a document.
            if let Some((better, changed)) = self.repair(&q.words, &q.rest, &cameras) {
                q = read(&better);
                read_as = changed;
            } else if q.route == Route::Structured && (!found.missing.is_empty() || !q.rest.is_empty() && q.range.is_none()) {
                q.route = Route::Document;
            } else {
                break;
            }
        }
        // A picture described by the vision model may say it. Then the source has the word too.
        let told = |c: &Chunk| q.looks.iter().any(|w| about(c).contains(&stem(w)));
        if !q.looks.is_empty() && !for_rules && !found.evidence.iter().any(|(_, c)| told(c)) {
            return Ok(abstain(q.route, "looks", &[], used));
        }
        if let Some(kind) = q.no_area.as_ref().filter(|_| found.evidence.is_empty()) {
            return Ok(abstain(q.route, "no_area", std::slice::from_ref(kind), used));
        }
        // People see what became of their words, also when nothing is found.
        let read_as = if read_as.is_empty() { String::new() } else { format!("\n{}", self.config.sentence("read_as", &read_as)) };
        // Many camera programs, Frigate's own model too, call a truck a car.
        let mut wider = false;
        let one_kind = !q.labels.is_empty() && !q.labels.contains("Vehicle") && q.labels.iter().all(|l| self.semantics.glossary.is_a(l, "Vehicle"));
        if found.evidence.is_empty() && q.route == Route::Structured && one_kind {
            let more = Question { labels: ["Vehicle".to_string()].into(), ..q.clone() };
            let vehicles = self.search(&more, &query.filters, limit).map_err(|e| e.to_string())?;
            if !vehicles.evidence.is_empty() {
                (found, wider) = (vehicles, true);
            }
        }
        if found.evidence.is_empty() {
            let reason = if found.missing.is_empty() { "nothing_found" } else { "not_covered" };
            let mut a = abstain(q.route, reason, &found.missing, used);
            if reason == "nothing_found" && matches!(q.route, Route::Structured | Route::Graph) {
                a.answer = self.nothing(&q, &query.filters).map_err(|e| e.to_string())?;
            }
            a.answer += &read_as;
            return Ok(a);
        }
        let mut kept: Vec<(f32, Chunk)> = vec![];
        for (score, c) in found.evidence {
            let more = tokens(&c.text);
            if !kept.is_empty() && used.max_context_tokens + more > limit.max_context_tokens {
                break;
            }
            used.max_context_tokens += more;
            kept.push((score, c));
        }
        used.top_k = kept.len();
        let citations = kept
            .iter()
            .map(|(score, c)| RagCitation {
                kind: match c.kind.as_str() {
                    "document" => CitationKind::Document,
                    "summary" => CitationKind::Summary,
                    "clip" => CitationKind::Clip,
                    _ => CitationKind::Event,
                },
                ref_id: c.ref_id.clone(),
                snippet: c.text.clone(),
                score: *score,
            })
            .collect();
        let mut answer = write(&q, &kept, found.total, &self.besides(&q, &query.filters, limit, now).map_err(|e| e.to_string())?);
        if wider {
            answer += &format!("\n{}", self.config.sentence("called_car", &[]));
        }
        if q.no_neighbours {
            answer += &format!("\n{}", self.config.sentence("no_neighbours", &[]));
        }
        answer += &read_as;
        if q.now {
            answer += &format!("\n{}", self.config.sentence("now", &[]));
        }
        Ok(RagAnswer { answer, citations, route: q.route, abstained: false, reason: None, budget_used: used, by_model: None })
    }

    /// What belongs next to a number: how many alerts are from today, or how many people the
    /// reports count that led to no alert.
    fn besides(&self, q: &Question, extra: &RagFilters, limit: RagBudget, now: f64) -> rusqlite::Result<String> {
        if q.route != Route::Structured || q.answered.is_some() {
            return Ok(String::new());
        }
        let f = self.filter(q, extra);
        if q.alerts && f.range.is_none() {
            let tz = self.semantics.timezone();
            let range = Some((midnight(local(now, tz).date_naive(), tz), now));
            return Ok(format!(", {} of them today", self.listed(q, &Filter { range, ..f }, limit)?.total));
        }
        if !q.count || q.alerts || q.event_types.is_some() || q.labels.is_empty() {
            return Ok(String::new());
        }
        // Counted like in the reports: long enough, and inside an area.
        let long = |c: &Chunk| self.semantics.enough_evidence(c.ends.unwrap_or_default() - c.starts.unwrap_or_default());
        let quiet = self.silent(q, extra)?.iter().filter(|c| c.zone.is_some() && long(c)).count();
        Ok(if quiet > 0 { format!(", and {quiet} more without an alert") } else { String::new() })
    }

    /// What was looked for, in words: an answer "nothing" is worth little without it.
    fn wanted(&self, q: &Question, f: &Filter) -> String {
        let plain = |x: &str| self.semantics.called(x);
        let kinds = q.event_types.iter().flatten().map(|t| event_store::title(t).to_lowercase()).collect::<Vec<_>>().join(" or ");
        let things = q.labels.iter().map(|l| self.semantics.glossary.labels(l).first().cloned().unwrap_or_else(|| l.to_lowercase()));
        let things = things.collect::<Vec<_>>().join(" or ");
        let mut out = match (things.is_empty(), kinds.is_empty()) {
            (true, true) if q.alerts => "alert".to_string(),
            (true, true) => "event".to_string(),
            (true, false) => kinds,
            (false, true) => things,
            (false, false) => format!("{things} ({kinds})"),
        };
        for (word, names) in [("in", &f.zones), ("on camera", &f.cameras)] {
            if let Some(names) = names {
                out += &format!(" {word} {}", names.iter().map(|n| plain(n)).collect::<Vec<_>>().join(", "));
            }
        }
        if let Some(state) = q.answered {
            out += &format!(" that {}", state.replace("answered", "was answered").replace("confirmed", "was confirmed"));
        }
        if let Some((from, to)) = f.range {
            let (from_text, to) = (clock(from, self.semantics.timezone()), clock(to, self.semantics.timezone()));
            out += &if from > 0.0 { format!(" from {from_text} to {to}") } else { format!(" before {to}") };
        }
        if let Some((from, to)) = q.clock {
            out += &format!(" between {:02}:{:02} and {:02}:{:02}", from / 60, from % 60, to / 60 % 24, to % 60);
        }
        out
    }

    fn nothing(&self, q: &Question, extra: &RagFilters) -> rusqlite::Result<String> {
        let f = self.filter(q, extra);
        let looked = self.wanted(q, &f);
        let mut out = if q.count { format!("0. No {looked} is stored.") } else { format!("No {looked} is stored.") };
        // "Nobody came in" is only half of it when people were seen where nobody may be.
        let other = if q.event_types.is_some() || q.answered.is_some() {
            self.listed(&Question { event_types: None, answered: None, ..q.clone() }, &Filter { event_types: None, ..f.clone() }, self.config.budget)?.total
        } else {
            0
        };
        if other > 0 {
            let events = if other == 1 { "1 other event is".into() } else { format!("{other} other events are") };
            out += &format!(" But {events} stored for the rest of your question. Ask \"what happened today\" to see them.");
        }
        let quiet = if q.answered.is_some() { vec![] } else { self.silent(q, extra)? };
        if let Some(last) = quiet.first() {
            out += &format!(
                " But {} seen without an alert, the last time {}: {}.",
                times(quiet.len()),
                clock(last.starts.unwrap_or_default(), self.semantics.timezone()),
                last.text
            );
            out += " Ask \"what was ignored\" to see more.";
        }
        out += &format!(" {}", self.config.sentence(if q.now { "now" } else { "proves_nothing" }, &[]));
        Ok(out)
    }

    /// Seen, but no alert came of it.
    fn silent(&self, q: &Question, extra: &RagFilters) -> rusqlite::Result<Vec<Chunk>> {
        let g = &self.semantics.glossary;
        let f = Filter { labels: None, kinds: vec![], ..self.filter(q, extra) };
        let wanted = extra.label.as_deref().map(|l| [g.resolve(l).unwrap_or(l).to_string()].into()).unwrap_or_else(|| q.labels.clone());
        let mut all = self.index.quiet(&f)?;
        all.retain(|c| wanted.is_empty() || c.label.as_deref().and_then(|l| g.resolve(l)).is_some_and(|c| wanted.iter().any(|w| g.is_a(c, w))));
        all.retain(|c| q.clock.is_none_or(|h| c.starts.is_some_and(|s| within(s, h, self.semantics.timezone()))));
        // Somebody who only came in first and was reported later is not "without an alert".
        let id = |c: &Chunk| c.ref_id.split(':').next().unwrap_or_default().to_string();
        let only_there = |c: &Chunk| c.event_type.as_deref() == Some("person_presence");
        if all.iter().any(only_there) {
            let events = self.index.list(&Filter { site: f.site.clone(), kinds: vec!["event".into()], ..Default::default() })?;
            let named: BTreeSet<String> = events.iter().chain(all.iter().filter(|c| !only_there(c))).map(id).collect();
            all.retain(|c| !only_there(c) || !named.contains(&id(c)));
        }
        Ok(all)
    }

    fn quiet(&self, q: &Question, extra: &RagFilters, limit: RagBudget) -> rusqlite::Result<RagAnswer> {
        let all = self.silent(q, extra)?;
        let used = RagBudget { top_k: all.len().min(limit.top_k), max_loops: 1, ..Default::default() };
        let looked = self.wanted(q, &self.filter(q, extra));
        if all.is_empty() {
            let answer = format!("No {looked} was seen without an alert.");
            return Ok(RagAnswer {
                answer,
                citations: vec![],
                route: q.route,
                abstained: true,
                reason: Some("nothing_found"),
                budget_used: used,
                by_model: None,
            });
        }
        let citations: Vec<_> = all
            .iter()
            .take(limit.top_k)
            .map(|c| {
                let name = |x: &Option<String>| x.as_deref().map_or("no area".into(), |x| self.semantics.called(x));
                let when = clock(c.starts.unwrap_or_default(), self.semantics.timezone());
                let snippet = format!("{} in {}, camera {}, {when}. No alert: {}", name(&c.label), name(&c.zone), name(&c.camera), c.text);
                RagCitation { kind: CitationKind::Event, ref_id: c.ref_id.clone(), snippet, score: 1.0 }
            })
            .collect();
        let mut out = vec![format!("{} seen without an alert, newest first:", times(all.len()))];
        out.extend(citations.iter().map(|c| format!("- {} [{}]", c.snippet, c.ref_id)));
        Ok(RagAnswer { answer: out.join("\n"), citations, route: q.route, abstained: false, reason: None, budget_used: used, by_model: None })
    }

    fn budget(&self, asked: Option<RagBudget>) -> RagBudget {
        let most = self.config.budget;
        asked.map_or(most, |a| RagBudget {
            top_k: a.top_k.clamp(1, most.top_k),
            max_rerank: a.max_rerank.clamp(1, most.max_rerank),
            max_context_tokens: a.max_context_tokens.clamp(1, most.max_context_tokens),
            max_loops: a.max_loops.clamp(1, most.max_loops),
        })
    }

    fn filter(&self, q: &Question, extra: &RagFilters) -> Filter {
        let g = &self.semantics.glossary;
        let kinds = corpora(q.route).iter().map(|k| k.to_string()).collect();
        if q.route == Route::Document {
            // A document has no camera, zone or time: these words are looked for in its text.
            return Filter { site: self.semantics.site().into(), kinds, ..Default::default() };
        }
        let one = |x: &Option<String>, or: &Option<BTreeSet<String>>| x.clone().map(|x| [x].into()).or_else(|| or.clone());
        let labels = extra.label.as_deref().map(|l| [g.resolve(l).unwrap_or(l).to_string()].into()).unwrap_or_else(|| q.labels.clone());
        let labels = (!labels.is_empty()).then(|| {
            // Stored labels are words of the camera software. The glossary says what they are.
            let mut stored = self.index.db.prepare("SELECT DISTINCT label FROM chunks WHERE label IS NOT NULL").expect("fixed query");
            let stored: Vec<String> = stored.query_map([], |r| r.get(0)).map(|r| r.flatten().collect()).unwrap_or_default();
            stored.into_iter().filter(|l| g.resolve(l).is_some_and(|c| labels.iter().any(|wanted| g.is_a(c, wanted)))).collect()
        });
        Filter {
            site: self.semantics.site().into(),
            kinds,
            cameras: one(&extra.camera, &q.cameras),
            zones: one(&extra.zone, &q.zones),
            labels,
            event_types: q.event_types.clone(),
            range: extra.time_range.map(|(a, b)| (a.timestamp() as f64, b.timestamp() as f64)).or(q.range),
        }
    }

    fn search(&self, q: &Question, extra: &RagFilters, limit: RagBudget) -> rusqlite::Result<Found> {
        let f = self.filter(q, extra);
        if q.no_area.is_some() && q.route != Route::Document {
            return Ok(Found { evidence: vec![], total: 0, compared: 0, missing: vec![] });
        }
        match q.route {
            Route::Document if q.setup => self.setup(q, extra, limit),
            Route::Structured | Route::Graph => self.listed(q, &f, limit),
            Route::Summary => self.summary(q, &f, limit),
            _ => self.ranked(q, &f, limit),
        }
    }

    /// The cameras and areas as they are set up: those that the question names, or all of them.
    fn setup(&self, q: &Question, extra: &RagFilters, limit: RagBudget) -> rusqlite::Result<Found> {
        let about = &self.semantics.about;
        if about.is_empty() {
            return Ok(self.not_set_up(q));
        }
        let camera = |id: &str| extra.camera.as_deref().map_or_else(|| q.cameras.as_ref().is_some_and(|c| c.contains(id)), |c| c == id);
        let area = |id: &str| extra.zone.as_deref().map_or_else(|| q.zones.as_ref().is_some_and(|z| z.contains(id)), |z| z == id);
        let of_areas = q.words.iter().any(|w| ["area", "areas", "zone", "zones"].contains(&w.as_str()));
        let mut wanted: Vec<String> = vec![];
        for c in about.cameras.iter().filter(|c| camera(&c.id)) {
            wanted.push(index::setup_ref("camera", &c.id));
            wanted.extend(c.areas.iter().filter(|_| of_areas).map(|a| index::setup_ref("area", &a.id)));
        }
        wanted.extend(about.areas().filter(|(_, a)| area(&a.id)).map(|(_, a)| index::setup_ref("area", &a.id)));
        if wanted.is_empty() {
            let kind = if of_areas { "area" } else { "camera" };
            wanted.push(index::setup_ref(kind, ""));
            wanted.extend(about.cameras.iter().filter(|_| !of_areas).map(|c| index::setup_ref(kind, &c.id)));
            wanted.extend(about.areas().filter(|_| of_areas).map(|(_, a)| index::setup_ref(kind, &a.id)));
        }
        let all = self.index.list(&self.filter(q, &RagFilters::default()))?;
        let mut told = BTreeSet::new();
        let found: Vec<_> = wanted.iter().filter(|w| told.insert(*w)).filter_map(|w| all.iter().find(|c| c.ref_id == *w)).cloned().collect();
        let (total, missing) = (found.len(), if found.is_empty() { q.words.clone() } else { vec![] });
        Ok(Found { evidence: found.into_iter().take(limit.top_k).map(|c| (1.0, c)).collect(), total, compared: total.min(limit.max_rerank), missing })
    }

    /// A new installation: nobody has saved a camera on the pages yet.
    fn not_set_up(&self, q: &Question) -> Found {
        let areas = q.words.iter().any(|w| ["area", "areas", "zone", "zones"].contains(&w.as_str()));
        let text = if areas {
            let names: Vec<_> = self.semantics.zones().map(|(z, _)| self.semantics.called(z)).collect();
            format!("No area is drawn on the settings pages yet. Until then the areas of the file zones.yaml count: {}", names.join(", "))
        } else {
            "No camera is set up on the settings pages yet. An administrator adds the first one on the page Cameras".to_string()
        };
        let kind = if areas { "area" } else { "camera" };
        let c = Chunk { kind: "document".into(), ref_id: index::setup_ref(kind, ""), site: self.semantics.site().into(), text, ..Default::default() };
        Found { evidence: vec![(1.0, c)], total: 1, compared: 1, missing: vec![] }
    }

    /// Exact filters. What the filters do not explain must be in the text of the events.
    fn listed(&self, q: &Question, f: &Filter, limit: RagBudget) -> rusqlite::Result<Found> {
        let mut all = self.index.list(f)?;
        if let Some(hours) = q.clock {
            all.retain(|c| c.starts.is_some_and(|s| within(s, hours, self.semantics.timezone())));
        }
        if let Some(state) = q.answered {
            all.retain(|c| c.text.ends_with(state));
        }
        // "Loading dock" also asks for the camera of that name, so its words count as known.
        // When nothing fits, all events say whether anybody has heard of a word: "nothing on the
        // roof" would be a wrong answer when no area is called so.
        let everything = if all.is_empty() && !q.rest.is_empty() {
            self.index.list(&Filter { site: f.site.clone(), kinds: f.kinds.clone(), ..Default::default() })?
        } else {
            vec![]
        };
        let known: BTreeSet<String> = if all.is_empty() { &everything } else { &all }.iter().flat_map(about).collect();
        let missing: Vec<String> = q.rest.iter().filter(|w| !known.is_empty() && !known.contains(&stem(w))).cloned().collect();
        if !missing.is_empty() {
            return Ok(Found { evidence: vec![], total: 0, compared: all.len().min(limit.max_rerank), missing });
        }
        all.retain(|c| q.rest.iter().all(|w| about(c).contains(&stem(w))));
        let total = all.len();
        Ok(Found { evidence: all.into_iter().take(limit.top_k).map(|c| (1.0, c)).collect(), total, compared: total.min(limit.max_rerank), missing: vec![] })
    }

    /// A finished summary of that period, and its events when they are few enough.
    fn summary(&self, q: &Question, f: &Filter, limit: RagBudget) -> rusqlite::Result<Found> {
        let events = self.listed(q, &Filter { kinds: vec!["event".into()], ..f.clone() }, limit)?;
        if events.total == 0 {
            return Ok(events);
        }
        let mut fits = self.index.list(&Filter { kinds: vec!["summary".into()], range: None, ..f.clone() })?;
        let slack = 60.0;
        fits.retain(|c| {
            let (s, e) = (c.starts.unwrap_or_default(), c.ends.unwrap_or_default());
            match f.range {
                None => c.ref_id.starts_with("summary:week:"),
                Some((from, to)) => {
                    (s - from).abs() < slack && (e - to).abs() < slack
                        || c.ref_id.starts_with("summary:day:") && s >= from - 86400.0 && e <= to + 86400.0 && e > from && s < to
                }
            }
        });
        // The period itself is better than its days.
        if let Some(i) = fits.iter().position(|c| {
            f.range.is_some_and(|(from, to)| (c.starts.unwrap_or_default() - from).abs() < slack && (c.ends.unwrap_or_default() - to).abs() < slack)
        }) {
            fits = vec![fits.swap_remove(i)];
        }
        fits.truncate(if f.range.is_none() { 1 } else { limit.top_k });
        let total = events.total;
        let mut evidence: Vec<_> = fits.into_iter().map(|c| (1.0, c)).collect();
        if evidence.is_empty() || total + evidence.len() <= limit.top_k {
            evidence.extend(events.evidence);
        }
        Ok(Found { evidence, total, compared: total.min(limit.max_rerank), missing: vec![] })
    }

    /// Words and vectors, joined by rank, then compared with the question once more.
    fn ranked(&self, q: &Question, f: &Filter, limit: RagBudget) -> rusqlite::Result<Found> {
        let flags = &self.config.flags;
        let terms = q.terms();
        let plain = q.words.iter().filter(|w| !text::is_stop(w)).cloned().collect::<Vec<_>>();
        let mut variants = vec![plain.clone()];
        if flags.multi_query {
            for concept in &q.concepts {
                variants.push(self.semantics.glossary.labels(concept).iter().flat_map(|l| text::words(l)).chain(q.rest.iter().cloned()).collect());
            }
        }
        let mut lists = vec![];
        for v in &variants {
            if flags.hybrid {
                lists.push(self.index.by_words(f, v, limit.max_rerank)?);
            }
            lists.push(self.index.by_vector(f, &self.embedder.embed(&v.join(" ")), flags.multi_representation, limit.max_rerank)?);
        }
        let mut points: BTreeMap<String, (f32, Chunk)> = BTreeMap::new();
        for (n, list) in lists.into_iter().enumerate() {
            for (rank, c) in list.into_iter().enumerate() {
                // Without fusion the first list decides and the others only fill up.
                let p = if flags.rag_fusion { 1.0 / (60.0 + rank as f32) } else { 1.0 / (1.0 + n as f32 * 1000.0 + rank as f32) };
                points.entry(c.ref_id.clone()).and_modify(|x| x.0 = if flags.rag_fusion { x.0 + p } else { x.0.max(p) }).or_insert((p, c));
            }
        }
        let mut best: Vec<(f32, Chunk)> =
            points.into_values().filter(|(_, c)| q.clock.is_none_or(|h| c.starts.is_none_or(|s| within(s, h, self.semantics.timezone())))).collect();
        best.sort_by(index::best_then_newest);
        // One camera or area of the settings only answers a question that is about it, and never
        // how often something happened.
        let how_often = q.count && (q.range.is_some() || q.clock.is_some());
        best.retain(|(_, c)| {
            let one = c.ref_id.strip_prefix("doc:settings#camera-").or_else(|| c.ref_id.strip_prefix("doc:settings#area-"));
            one.is_none_or(|id| {
                let named = [&q.zones, &q.cameras].into_iter().flatten().any(|ids| ids.contains(id));
                !how_often && (named || stems(self.semantics.about.name(id).unwrap_or(id)).iter().any(|s| terms.contains(s)))
            })
        });
        best.truncate(limit.max_rerank);
        let compared = best.len();

        let started = Instant::now();
        let asked = self.embedder.embed(&plain.join(" "));
        // Grading: what share of the question is this source about?
        for (score, c) in &mut best {
            let relevant = self.relevance(q, &terms, &asked, c);
            *score = if flags.rerank || relevant < self.config.min_relevance { relevant } else { self.config.min_relevance + *score };
        }
        if flags.rerank {
            best.sort_by(index::best_then_newest);
        }
        event_store::telemetry::observe("rag_rerank_latency_ms", started.elapsed().as_secs_f64() * 1000.0);
        best.retain(|(s, _)| *s >= self.config.min_relevance);
        // Sources far behind the best one are noise.
        let top = best.first().map_or(0.0, |b| b.0);
        best.retain(|(s, _)| *s >= top * 0.75);
        let missing = if best.is_empty() { plain } else { vec![] };
        let total = best.len();
        best.truncate(limit.top_k);
        Ok(Found { evidence: best, total, compared, missing })
    }

    fn relevance(&self, q: &Question, terms: &[String], asked: &[f32], c: &Chunk) -> f32 {
        if terms.is_empty() {
            return 0.0;
        }
        let has = about(c);
        // A word counts when the source has it, or another word for the same thing.
        let same = |t: &String| {
            q.concepts.iter().map(|k| self.semantics.glossary.labels(k)).any(|labels| {
                let labels: Vec<BTreeSet<String>> = labels.iter().map(|l| stems(l).into_iter().collect()).collect();
                labels.iter().any(|l| l.contains(t)) && labels.iter().any(|l| !l.is_empty() && l.is_subset(&has))
            })
        };
        // "cleaner" and "cleaning" begin alike: worth less than the same word.
        let alike = |t: &String| t.len() >= 5 && has.iter().any(|h| h.len() >= 5 && h.get(..5) == t.get(..5));
        let worth = |t: &String| {
            if has.contains(t) || same(t) || c.kind == "document" && says(&c.text, t) {
                1.0
            } else if alike(t) {
                0.7
            } else {
                0.0
            }
        };
        let covered = terms.iter().map(worth).sum::<f32>() / terms.len() as f32;
        let head: BTreeSet<String> = stems(c.text.split(':').next().unwrap_or_default()).into_iter().collect();
        let in_head = terms.iter().filter(|t| head.contains(*t)).count() as f32 / terms.len() as f32;
        0.7 * covered + 0.15 * in_head + 0.15 * cosine(asked, &self.embedder.embed(&c.text)).max(0.0)
    }

    /// Replaces words that nobody knows by the nearest word that is known: the new question, and
    /// "truk as truck" for each change. `unknown` are the words that nothing explained: "near"
    /// has a meaning, so it never becomes "bear".
    fn repair(&self, words: &[String], unknown: &[String], cameras: &[String]) -> Option<(String, Vec<String>)> {
        let g = &self.semantics.glossary;
        let mut known: BTreeSet<String> =
            self.semantics.zones().flat_map(|(z, _)| text::words(&z.replace('_', " "))).chain(cameras.iter().flat_map(|c| text::words(c))).collect();
        known.extend(self.semantics.about.cameras.iter().flat_map(|c| text::words(&c.name)));
        known.extend(self.semantics.about.areas().flat_map(|(_, a)| text::words(&a.name)));
        known.extend(g.words().flat_map(text::words));
        known.extend(self.config.words.document.iter().chain(&self.config.words.summary).flat_map(|w| text::words(w)));
        known.extend(
            ["yesterday", "today", "tonight", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "night", "week", "camera", "month"]
                .map(String::from),
        );
        known.extend(["january", "february", "august", "september", "october", "november", "december"].map(String::from));
        let stems: BTreeSet<String> = known.iter().map(|w| stem(w)).collect();
        let mut changed = vec![];
        let better = words.iter().map(|w| {
            if w.len() < 4 || !unknown.contains(w) || text::is_stop(w) || stems.contains(&stem(w)) {
                return w.clone();
            }
            let near = known.iter().filter(|k| k.len() >= 4 && text::mistyped(w, k)).map(|k| (distance(w, k), k)).min();
            near.map_or_else(
                || w.clone(),
                |(_, k)| {
                    changed.push(format!("\"{w}\" as \"{k}\""));
                    k.clone()
                },
            )
        });
        let better = better.collect::<Vec<_>>().join(" ");
        (!changed.is_empty()).then_some((better, changed))
    }

    /// For questions about this answer later. Kept in the index file, on site.
    pub fn record(&self, question: &str, a: &RagAnswer) {
        use event_store::telemetry::add;
        let route = event_store::tag(&a.route);
        add("rag_queries_total", "route", &route, 1.0);
        if let Some(reason) = a.reason {
            add("rag_abstain_total", "reason", reason, 1.0);
        }
        for c in &a.citations {
            add("rag_citations_total", "kind", &event_store::tag(&c.kind), 1.0);
        }
        let refs: Vec<&str> = a.citations.iter().map(|c| c.ref_id.as_str()).collect();
        let _ = self.index.db.execute(
            "INSERT INTO questions VALUES(?1,?2,?3,?4,?5,?6)",
            rusqlite::params![event_store::now(), text::mask(question), route, a.abstained, a.reason, serde_json::json!(refs).to_string()],
        );
    }

    pub fn timezone(&self) -> chrono_tz::Tz {
        self.semantics.timezone()
    }
}

fn corpora(route: Route) -> &'static [&'static str] {
    match route {
        Route::Structured | Route::Graph => &["event"],
        Route::Summary => &["event", "summary"],
        Route::Document => &["document"],
        Route::Semantic | Route::Refused => &["event", "clip", "document"],
    }
}

fn about(c: &Chunk) -> BTreeSet<String> {
    stems(&format!("{} {}", c.text, c.synonyms)).into_iter().collect()
}

/// Rules are written in other words than questions: "may unload from 07:00 to 11:00" is about
/// "allowed" and about "morning". `t` is the stem of a word of the question.
fn says(text: &str, t: &str) -> bool {
    if ["allow", "permit", "permitt"].contains(&t) {
        let words = text::words(text);
        return words.iter().any(|w| ["may", "allowed", "permitted", "permission", "forbidden"].contains(&w.as_str()));
    }
    let part = match t {
        "morn" => (5 * 60, 12 * 60),
        "afternoon" => (12 * 60, 18 * 60),
        "even" => (17 * 60, 24 * 60),
        _ => return false,
    };
    // "07:00 to 11:00", "09:00-18:00"
    let clock = |w: &str| {
        let (h, m) = w.split_once(':')?;
        let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        (h < 25 && m < 60).then_some(h * 60 + m)
    };
    let times: Vec<Option<u32>> = text.split(|c: char| !c.is_ascii_digit() && c != ':').filter(|w| !w.is_empty()).map(clock).collect();
    times.windows(2).filter_map(|w| w[0].zip(w[1])).any(|(from, to)| from < to && from < part.1 && to > part.0)
}

fn times(n: usize) -> String {
    if n == 1 {
        "1 time something was".into()
    } else {
        format!("{n} times something was")
    }
}

/// The answer is the evidence, word for word, with its reference. Nothing is added but the
/// number of events. SEAM (language model): a local model may write this instead, and
/// every sentence must keep its reference.
fn write(q: &Question, kept: &[(f32, Chunk)], total: usize, besides: &str) -> String {
    let line = |c: &Chunk| format!("{} [{}]", c.text, c.ref_id);
    let events = kept.iter().filter(|(_, c)| c.kind == "event").count();
    let mut out: Vec<String> = kept.iter().filter(|(_, c)| c.kind != "event").map(|(_, c)| line(c)).collect();
    if events > 0 && matches!(q.route, Route::Structured | Route::Graph) {
        let cameras: BTreeSet<_> = kept.iter().filter_map(|(_, c)| c.camera.as_deref()).collect();
        let on = if cameras.len() > 1 { format!(" on the cameras {}", cameras.into_iter().collect::<Vec<_>>().join(", ")) } else { String::new() };
        let what = if q.alerts { "alert" } else { "event" };
        out.push(match (total, events) {
            (1, _) => format!("1 {what}{besides}:"),
            (t, e) if t == e => format!("{t} {what}s{on}{besides}, newest first:"),
            (t, e) => format!("{t} {what}s{besides}. The newest {e}{on}:"),
        });
    }
    out.extend(kept.iter().filter(|(_, c)| c.kind == "event").map(|(_, c)| format!("- {}", line(c))));
    out.join("\n")
}

/// "Tue 22 Dec 2026 23:14" in the time of the site.
pub fn clock(t: f64, tz: chrono_tz::Tz) -> String {
    local(t, tz).format("%a %-d %b %Y %H:%M").to_string()
}

#[cfg(test)]
mod tests {
    use super::says;

    #[test]
    fn a_time_in_a_rule_is_a_part_of_the_day() {
        let rule = "Delivery times: Trucks may unload from 07:00 to 11:00.";
        assert!(says(rule, "morn") && says(rule, "allow"));
        assert!(!says(rule, "afternoon") && !says(rule, "even") && !says(rule, "truck"));
        assert!(says("Open 09:00-18:00", "afternoon") && !says("Open at 09:00", "morn"), "one time is no span");
        for odd in ["", "ratio 16:9, 99:99 to 25:61", ":", "07:00 to :", "Call 112"] {
            assert!(!says(odd, "morn") && !says(odd, "allow"), "{odd}");
        }
    }
}
