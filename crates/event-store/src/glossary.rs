//! From a word to a concept, through semantics/glossary.ttl (SKOS). Nothing else in
//! Arivien compares business words as text.

use oxrdf::{NamedOrBlankNode, Term};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const NS: &str = "https://arivien.local/ns#";
const SKOS: &str = "http://www.w3.org/2004/02/skos/core#";
const VERSION: &str = "http://www.w3.org/2002/07/owl#versionInfo";

#[derive(Clone, Debug, Default)]
pub struct Glossary {
    pub version: String,
    /// word or phrase in small letters -> concept without the namespace
    words: BTreeMap<String, String>,
    labels: BTreeMap<String, Vec<String>>,
    broader: BTreeMap<String, String>,
}

/// Small letters, single spaces, no punctuation at the ends of words.
pub fn plain(text: &str) -> String {
    let words = text.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == ':' || c == '\''));
    words.map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").replace('-', " ")
}

impl Glossary {
    pub fn load(file: impl AsRef<Path>) -> Result<Self, String> {
        let text = std::fs::read_to_string(file).map_err(|e| format!("glossary.ttl: {e}"))?;
        let mut g = Self::default();
        for triple in oxttl::TurtleParser::new().for_slice(&text) {
            let t = triple.map_err(|e| format!("glossary.ttl: {e}"))?;
            let NamedOrBlankNode::NamedNode(subject) = &t.subject else { continue };
            let Some(concept) = subject.as_str().strip_prefix(NS) else { continue };
            match (t.predicate.as_str().strip_prefix(SKOS), &t.object) {
                (Some("prefLabel" | "altLabel"), Term::Literal(l)) => {
                    let word = plain(l.value());
                    if let Some(other) = g.words.insert(word.clone(), concept.into()).filter(|o| o != concept) {
                        return Err(format!("glossary.ttl: {word:?} means both {other} and {concept}"));
                    }
                    g.labels.entry(concept.into()).or_default().push(word);
                }
                (Some("exactMatch"), Term::NamedNode(n)) => {
                    if let Some(name) = n.as_str().strip_prefix(NS) {
                        g.words.insert(name.into(), concept.into());
                    }
                }
                (Some("broader"), Term::NamedNode(n)) => {
                    g.broader.insert(concept.into(), n.as_str().trim_start_matches(NS).into());
                }
                (None, Term::Literal(l)) if t.predicate.as_str() == VERSION => g.version = l.value().into(),
                _ => {}
            }
        }
        if g.version.is_empty() || g.words.is_empty() {
            return Err("glossary.ttl: no version or no words".into());
        }
        Ok(g)
    }

    pub fn resolve(&self, term: &str) -> Option<&str> {
        self.words.get(term).or_else(|| self.words.get(&plain(term))).map(String::as_str)
    }

    /// The concept itself or one above it: a truck is a vehicle.
    pub fn is_a(&self, concept: &str, wanted: &str) -> bool {
        let mut at = Some(concept);
        for _ in 0..10 {
            match at {
                Some(c) if c == wanted => return true,
                Some(c) => at = self.broader.get(c).map(String::as_str),
                None => return false,
            }
        }
        false
    }

    pub fn labels(&self, concept: &str) -> &[String] {
        self.labels.get(concept).map_or(&[], Vec::as_slice)
    }

    /// Every word and phrase that is known.
    pub fn words(&self) -> impl Iterator<Item = &str> {
        self.words.keys().map(String::as_str)
    }

    /// Every concept named in a text, longest phrase first, and the words left over.
    pub fn read(&self, text: &str) -> (BTreeSet<String>, Vec<String>) {
        let text = plain(text);
        let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
        let (mut found, mut rest, mut i) = (BTreeSet::new(), vec![], 0);
        while i < words.len() {
            let hit = (1..=5.min(words.len() - i)).rev().find_map(|n| self.words.get(&words[i..i + n].join(" ")).map(|c| (n, c)));
            match hit {
                Some((n, concept)) => {
                    found.insert(concept.clone());
                    i += n;
                }
                None => {
                    rest.push(words[i].to_string());
                    i += 1;
                }
            }
        }
        (found, rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glossary() -> Glossary {
        Glossary::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../../semantics/glossary.ttl")).unwrap()
    }

    #[test]
    fn everyday_words_lead_to_one_concept() {
        let g = glossary();
        for word in ["intruder", "Break-in", "unauthorized_presence"] {
            assert_eq!(g.resolve(word), Some("UnauthorizedPresence"), "{word}");
        }
    }

    #[test]
    fn a_truck_is_a_vehicle_but_a_dog_is_not() {
        let g = glossary();
        assert!(g.is_a(g.resolve("lorry").unwrap(), "Vehicle") && !g.is_a("Dog", "Vehicle"));
    }

    #[test]
    fn the_longest_phrase_wins() {
        let (found, rest) = glossary().read("Any vehicle dwell anomaly yesterday?");
        assert_eq!((found.into_iter().collect::<Vec<_>>(), rest), (vec!["VehicleDwell".to_string()], vec!["any".to_string(), "yesterday".into()]));
    }
}
