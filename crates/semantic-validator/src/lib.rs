//! The logical boundary around everything that guesses. Facts come in as JSON-LD, join
//! the ontology and the site graph, and are checked against the shapes. No model, no
//! network, less than 5 ms.

pub mod graph;
pub mod shacl;

use event_store::glossary::{Glossary, NS};
use event_store::semantics::Semantics;
use event_store::EventType;
use graph::{arv, json_ld, owl, turtle, Fact, Graph, TYPE};
use serde_json::{json, Value};
use shacl::{Shape, Violation};
use std::collections::BTreeSet;
use std::path::Path;

pub struct Validator {
    /// Ontology and site graph with everything that follows from them.
    base: Graph,
    shapes: Vec<Shape>,
    pub glossary: Glossary,
    version: String,
}

fn load(file: &Path) -> Result<Vec<Fact>, String> {
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let text = std::fs::read_to_string(file).map_err(|e| format!("{name}: {e}"))?;
    turtle(&text).map_err(|e| format!("{name}: {e}"))
}

/// The version stamp, and the facts without it.
fn stamped(file: &Path) -> Result<(String, Vec<Fact>), String> {
    let (stamp, facts): (Vec<_>, Vec<_>) = load(file)?.into_iter().partition(|f| f[1] == owl("versionInfo"));
    match stamp.as_slice() {
        [one] => Ok((shacl::text(&one[2]).into(), facts)),
        _ => Err(format!("{}: exactly one owl:versionInfo is needed", file.display())),
    }
}

/// <https://arivien.local/ns#Zone> -> arv:Zone
pub fn short(term: &str) -> String {
    let t = term.trim_start_matches('<').trim_end_matches('>');
    t.strip_prefix(NS).map_or_else(|| t.strip_prefix("https://arivien.local/id/").unwrap_or(t).to_string(), |n| format!("arv:{n}"))
}

impl Validator {
    pub fn load(semantics: impl AsRef<Path>, policies: impl AsRef<Path>) -> Result<Self, String> {
        let (dir, policies) = (semantics.as_ref(), policies.as_ref());
        let (ontology, t_box) = stamped(&dir.join("ontology.owl.ttl"))?;
        let (kg, a_box) = stamped(&dir.join("kg.rdf.ttl"))?;
        let (rules, shape_facts) = stamped(&policies.join("shacl/guardrails.shacl.ttl"))?;
        let glossary = Glossary::load(dir.join("glossary.ttl"))?;
        let mut base = Graph::default();
        base.add(t_box.into_iter().chain(a_box));
        let v = Self { version: format!("{ontology};{kg};{};{rules}", glossary.version), shapes: shacl::read(shape_facts)?, base, glossary };
        v.agrees_with(&Semantics::load(dir)?)?;
        v.same_high_risk(&policies.join("policy.json"))?;
        let everything = v.base.facts().flat_map(|f| [f[0].clone(), f[2].clone()]).collect();
        match v.check(&v.base, &everything).first() {
            Some(bad) => Err(format!("kg.rdf.ttl: {}: {}", short(&bad.node), bad.message)),
            None => Ok(v),
        }
    }

    /// zones.yaml and the site graph describe the same zones. Two truths would be none.
    fn agrees_with(&self, s: &Semantics) -> Result<(), String> {
        let camel = |class: &str| class.split('_').map(|w| w[..1].to_uppercase() + &w[1..]).collect::<String>() + "Zone";
        let zone = |name: &str| format!("<{}>", event_store::gates::iri("zone", name));
        for (name, class) in s.zones() {
            if !self.base.has(&zone(name), TYPE, &arv(&camel(class))) {
                return Err(format!("zones.yaml has {name} as {class}, kg.rdf.ttl must have it as arv:{}", camel(class)));
            }
            if !self.base.has(&zone(name), &arv("locatedIn"), &format!("<{}>", event_store::gates::iri("site", s.site()))) {
                return Err(format!("kg.rdf.ttl: {name} is not in the site {}", s.site()));
            }
        }
        let known: BTreeSet<String> = s.zones().map(|(name, _)| zone(name)).collect();
        match self.base.subjects(TYPE, &arv("Zone")).find(|z| !known.contains(*z)) {
            Some(z) => Err(format!("kg.rdf.ttl has {}, zones.yaml does not", short(z))),
            None => Ok(()),
        }
    }

    /// The ontology and the policy name the same events that need a person.
    fn same_high_risk(&self, file: &Path) -> Result<(), String> {
        let policy: Value = std::fs::read_to_string(file)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
            .map_err(|e| format!("policy.json: {e}"))?;
        let listed: Result<Vec<EventType>, _> = serde_json::from_value(policy["high_risk_events"].clone());
        let listed: BTreeSet<String> = listed.map_err(|e| format!("policy.json: {e}"))?.iter().map(|t| arv(&format!("{t:?}"))).collect();
        let classes: BTreeSet<String> = self.base.subjects(&graph::rdfs("subClassOf"), &arv("HighRiskEvent")).cloned().collect();
        if listed == classes {
            Ok(())
        } else {
            Err("policy.json and ontology.owl.ttl name different high-risk events".into())
        }
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn graph(&self) -> &Graph {
        &self.base
    }

    pub fn shape_names(&self) -> Vec<String> {
        self.shapes.iter().map(|s| short(&s.name)).collect()
    }

    /// Everything known, together with the new facts and what follows from them.
    fn join(&self, data: &str) -> Result<(Graph, BTreeSet<String>), String> {
        let new = json_ld(data)?;
        if new.is_empty() {
            return Err("no facts in this message".into());
        }
        // A message adds facts. It cannot change what a zone is or what a word means.
        let vocabulary = |t: &str| t.contains("www.w3.org/2002/07/owl#") || t.contains("www.w3.org/2000/01/rdf-schema#");
        if let Some(f) = new.iter().find(|f| self.base.about(&f[0]).next().is_some() || f.iter().any(|t| vocabulary(t))) {
            return Err(format!("a message may not change {}", short(&f[0])));
        }
        let nodes = new.iter().flat_map(|f| [f[0].clone(), f[2].clone()]).filter(|n| !n.starts_with('"')).collect();
        let mut g = self.base.clone();
        g.add(new);
        Ok((g, nodes))
    }

    fn check(&self, g: &Graph, nodes: &BTreeSet<String>) -> Vec<Violation> {
        let mut found: Vec<Violation> = self.shapes.iter().flat_map(|s| s.check(g, nodes)).collect();
        found.extend(g.contradictions().into_iter().map(|(node, a, b)| Violation {
            message: format!("{} cannot be both {} and {} (owl:disjointWith)", short(&node), short(&a), short(&b)),
            node,
            path: None,
            shape: a,
            component: "NotConstraintComponent",
        }));
        found
    }

    /// JSON-LD in, sh:ValidationReport out.
    pub fn validate(&self, data: &str) -> Result<Value, String> {
        let (g, nodes) = self.join(data)?;
        let found = self.check(&g, &nodes);
        let id = |term: &str| json!({"@id": term.trim_start_matches('<').trim_end_matches('>')});
        let results: Vec<Value> = found
            .iter()
            .map(|v| {
                let mut r = json!({
                    "@type": "sh:ValidationResult", "sh:focusNode": id(&v.node), "sh:sourceShape": id(&v.shape), "sh:resultMessage": v.message,
                    "sh:sourceConstraintComponent": {"@id": format!("sh:{}", v.component)}, "sh:resultSeverity": {"@id": "sh:Violation"},
                });
                if let Some(p) = &v.path {
                    r["sh:resultPath"] = id(p);
                }
                r
            })
            .collect();
        Ok(json!({
            "@context": {"sh": "http://www.w3.org/ns/shacl#", "arv": NS}, "@type": "sh:ValidationReport",
            "sh:conforms": results.is_empty(), "sh:result": results, "arv:version": self.version,
        }))
    }

    /// What follows from the new facts, beyond what was said.
    pub fn infer(&self, data: &str) -> Result<Vec<Fact>, String> {
        let said: BTreeSet<Fact> = json_ld(data)?.into_iter().collect();
        let (g, _) = self.join(data)?;
        let known: BTreeSet<&Fact> = self.base.facts().collect();
        Ok(g.facts().filter(|f| !known.contains(f) && !said.contains(*f)).cloned().collect())
    }

    /// semantics/kg.inferred.ttl: the site graph with everything that follows from it.
    pub fn inferred_file(&self) -> String {
        let mine = |t: &str| t.starts_with("<https://arivien.local/id/");
        let lines: String = self.base.facts().filter(|f| mine(&f[0])).map(|f| format!("{} {} {} .\n", f[0], f[1], f[2])).collect();
        format!("# Made by: make kg-infer. Do not edit. {}\n{lines}", self.version)
    }
}
