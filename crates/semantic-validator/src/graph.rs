//! Facts as triples, and the OWL-RL rules that ontology.owl.ttl uses. Terms are kept in
//! their N-Triples form: <iri>, "text"^^<type>, _:blank.

use oxrdf::Triple;
use std::collections::{BTreeMap, BTreeSet};

pub const TYPE: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";

pub fn rdfs(name: &str) -> String {
    format!("<{RDFS}{name}>")
}

pub fn owl(name: &str) -> String {
    format!("<{OWL}{name}>")
}

pub fn arv(name: &str) -> String {
    format!("<{}{name}>", event_store::glossary::NS)
}

pub type Fact = [String; 3];

#[derive(Clone, Debug, Default)]
pub struct Graph {
    facts: BTreeSet<Fact>,
    by_subject: BTreeMap<(String, String), BTreeSet<String>>,
    by_object: BTreeMap<(String, String), BTreeSet<String>>,
}

fn fact(t: Triple) -> Fact {
    [t.subject.to_string(), t.predicate.to_string(), t.object.to_string()]
}

pub fn turtle(text: &str) -> Result<Vec<Fact>, String> {
    oxttl::TurtleParser::new().for_slice(text).map(|t| t.map(fact).map_err(|e| e.to_string())).collect()
}

/// JSON-LD with its context inside. Contexts from the network are not loaded.
pub fn json_ld(text: &str) -> Result<Vec<Fact>, String> {
    let quads = oxjsonld::JsonLdParser::new().for_slice(text);
    quads.map(|q| q.map(|q| [q.subject.to_string(), q.predicate.to_string(), q.object.to_string()]).map_err(|e| e.to_string())).collect()
}

impl Graph {
    fn insert(&mut self, f: &Fact) -> bool {
        if !self.facts.insert(f.clone()) {
            return false;
        }
        self.by_subject.entry((f[0].clone(), f[1].clone())).or_default().insert(f[2].clone());
        self.by_object.entry((f[1].clone(), f[2].clone())).or_default().insert(f[0].clone());
        true
    }

    pub fn facts(&self) -> impl Iterator<Item = &Fact> {
        self.facts.iter()
    }

    pub fn objects(&self, subject: &str, predicate: &str) -> impl Iterator<Item = &String> {
        self.by_subject.get(&(subject.into(), predicate.into())).into_iter().flatten()
    }

    pub fn subjects(&self, predicate: &str, object: &str) -> impl Iterator<Item = &String> {
        self.by_object.get(&(predicate.into(), object.into())).into_iter().flatten()
    }

    pub fn has(&self, s: &str, p: &str, o: &str) -> bool {
        self.by_subject.get(&(s.into(), p.into())).is_some_and(|x| x.contains(o))
    }

    /// Everything that is said about this node.
    pub fn about<'a>(&'a self, subject: &'a str) -> impl Iterator<Item = &'a Fact> {
        self.facts.range([subject.to_string(), String::new(), String::new()]..).take_while(move |f| f[0] == subject)
    }

    /// Adds facts and everything that follows from them, until nothing new appears.
    pub fn add(&mut self, new: impl IntoIterator<Item = Fact>) {
        let mut todo: Vec<Fact> = new.into_iter().collect();
        while let Some(f) = todo.pop() {
            if self.insert(&f) {
                self.follows(&f, &mut todo);
            }
        }
    }

    fn follows(&self, f: &Fact, out: &mut Vec<Fact>) {
        let [s, p, o] = f;
        let is = |x: &str, class: &str| self.has(x, TYPE, &owl(class));
        let mut push = |s: &str, p: &str, o: &str| out.push([s.into(), p.into(), o.into()]);

        // What the schema says about this fact
        for wider in self.objects(p, &rdfs("subPropertyOf")) {
            push(s, wider, o);
        }
        for class in self.objects(p, &rdfs("domain")) {
            push(s, TYPE, class);
        }
        for class in self.objects(p, &rdfs("range")) {
            push(o, TYPE, class);
        }
        for inverse in self.objects(p, &owl("inverseOf")).chain(self.subjects(&owl("inverseOf"), p)) {
            push(o, inverse, s);
        }
        if is(p, "SymmetricProperty") {
            push(o, p, s);
        }
        if is(p, "TransitiveProperty") {
            self.objects(o, p).for_each(|further| push(s, p, further));
            self.subjects(p, s).for_each(|before| push(before, p, o));
        }
        if p == TYPE {
            self.objects(o, &rdfs("subClassOf")).for_each(|wider| push(s, TYPE, wider));
        }

        // A new sentence of the schema applies to facts that are there already
        let again = |predicate: &str| self.facts.iter().filter(|f| f[1] == predicate).cloned().collect::<Vec<_>>();
        if *p == rdfs("subClassOf") {
            self.objects(o, p).for_each(|wider| push(s, p, wider));
            self.subjects(p, s).for_each(|narrower| push(narrower, p, o));
            self.subjects(TYPE, s).for_each(|member| push(member, TYPE, o));
        } else if *p == rdfs("subPropertyOf") {
            again(s).iter().for_each(|f| push(&f[0], o, &f[2]));
        } else if *p == rdfs("domain") {
            again(s).iter().for_each(|f| push(&f[0], TYPE, o));
        } else if *p == rdfs("range") {
            again(s).iter().for_each(|f| push(&f[2], TYPE, o));
        } else if *p == owl("inverseOf") {
            again(s).iter().for_each(|f| push(&f[2], o, &f[0]));
            again(o).iter().for_each(|f| push(&f[2], s, &f[0]));
        } else if p == TYPE && *o == owl("SymmetricProperty") {
            again(s).iter().for_each(|f| push(&f[2], s, &f[0]));
        } else if p == TYPE && *o == owl("TransitiveProperty") {
            again(s).iter().for_each(|f| self.objects(&f[2], s).for_each(|further| push(&f[0], s, further)));
        }
    }

    /// (node, class, class) for everything that is two things which exclude each other.
    pub fn contradictions(&self) -> Vec<(String, String, String)> {
        let mut found = vec![];
        for f in self.facts.iter().filter(|f| f[1] == owl("disjointWith")) {
            found.extend(self.subjects(TYPE, &f[0]).filter(|n| self.has(n, TYPE, &f[2])).map(|n| (n.clone(), f[0].clone(), f[2].clone())));
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PREFIX: &str =
        "@prefix a: <https://arivien.local/ns#> . @prefix owl: <http://www.w3.org/2002/07/owl#> . @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> . ";

    fn graph(text: &str) -> Graph {
        let mut g = Graph::default();
        g.add(turtle(&format!("{PREFIX}{text}")).unwrap());
        g
    }

    #[test]
    fn a_place_inside_a_place_is_inside_the_outer_one() {
        let g = graph("a:cam a:in a:zone . a:zone a:in a:site . a:in a owl:TransitiveProperty .");
        assert!(g.has(&arv("cam"), &arv("in"), &arv("site")));
    }

    #[test]
    fn the_order_of_sentences_does_not_matter() {
        let facts = [
            "a:x a a:Dog .",
            "a:Dog rdfs:subClassOf a:Animal .",
            "a:Animal rdfs:subClassOf a:Thing .",
            "a:y a:near a:x .",
            "a:near a owl:SymmetricProperty ; rdfs:domain a:Place .",
        ];
        let all = |g: Graph| g.facts().cloned().collect::<Vec<_>>();
        let forwards = graph(&facts.join(" "));
        assert!(forwards.has(&arv("x"), TYPE, &arv("Thing")) && forwards.has(&arv("x"), TYPE, &arv("Place")));
        assert_eq!(all(forwards), all(graph(&facts.iter().rev().copied().collect::<Vec<_>>().join(" "))));
    }

    #[test]
    fn two_classes_that_exclude_each_other_are_found() {
        let g = graph("a:A owl:disjointWith a:B . a:B1 rdfs:subClassOf a:B . a:x a a:A, a:B1 . a:y a a:A .");
        assert_eq!(g.contradictions(), [(arv("x"), arv("A"), arv("B"))]);
    }
}
