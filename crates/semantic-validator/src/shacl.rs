//! The part of SHACL Core that policies/shacl uses. A constraint that is not known here
//! stops the service at its start: a rule that is silently ignored would be worse than none.

use crate::graph::{Fact, Graph, TYPE};
use std::collections::BTreeSet;

const SH: &str = "http://www.w3.org/ns/shacl#";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

#[derive(Clone, Debug, PartialEq)]
enum Rule {
    MinCount(usize),
    MaxCount(usize),
    MinInclusive(f64),
    MaxInclusive(f64),
    Class(String),
    HasValue(String),
    /// sh:nodeKind sh:IRI, the only kind that is used
    IsIri,
    LessThanOrEquals(String),
    Disjoint(String),
    Property(Shape),
    Not(Shape),
    Or(Vec<Shape>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub name: String,
    pub targets: Vec<String>,
    path: Option<String>,
    rules: Vec<Rule>,
    message: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Violation {
    pub node: String,
    pub path: Option<String>,
    pub shape: String,
    pub component: &'static str,
    pub message: String,
}

/// The value of a literal in N-Triples form.
pub fn text(term: &str) -> &str {
    term.strip_prefix('"').and_then(|t| t.rfind('"').map(|end| &t[..end])).unwrap_or(term)
}

fn number(term: &str) -> Option<f64> {
    term.starts_with('"').then(|| text(term).parse().ok()).flatten().filter(|n: &f64| n.is_finite())
}

/// Every named node shape in the file.
pub fn read(facts: Vec<Fact>) -> Result<Vec<Shape>, String> {
    let mut g = Graph::default();
    g.add(facts);
    let shapes = g.subjects(TYPE, &format!("<{SH}NodeShape>")).map(|s| shape(&g, s, s, 0)).collect::<Result<Vec<_>, _>>()?;
    match shapes.iter().find(|s| s.targets.is_empty()) {
        _ if shapes.is_empty() => Err("no shapes".into()),
        Some(s) => Err(format!("{} has no target", s.name)),
        None => Ok(shapes),
    }
}

fn shape(g: &Graph, node: &str, name: &str, depth: usize) -> Result<Shape, String> {
    if depth > 8 {
        return Err(format!("{name} is nested too deep"));
    }
    let mut s = Shape { name: name.into(), targets: vec![], path: None, rules: vec![], message: None };
    for [_, p, o] in g.about(node) {
        let count = || text(o).parse::<usize>().map_err(|_| format!("{name}: {o} is not a count"));
        let limit = || number(o).ok_or_else(|| format!("{name}: {o} is not a number"));
        let inner = |n: &str| shape(g, n, name, depth + 1);
        if p == TYPE {
            continue;
        }
        let Some(word) = p.strip_prefix('<').and_then(|p| p.strip_prefix(SH)).map(|p| p.trim_end_matches('>')) else {
            return Err(format!("{name}: {p} is not SHACL"));
        };
        let rule = match word {
            "targetClass" => {
                s.targets.push(o.clone());
                continue;
            }
            "path" if o.starts_with('<') => {
                s.path = Some(o.clone());
                continue;
            }
            "message" => {
                s.message = Some(text(o).into());
                continue;
            }
            "minCount" => Rule::MinCount(count()?),
            "maxCount" => Rule::MaxCount(count()?),
            "minInclusive" => Rule::MinInclusive(limit()?),
            "maxInclusive" => Rule::MaxInclusive(limit()?),
            "class" => Rule::Class(o.clone()),
            "hasValue" => Rule::HasValue(o.clone()),
            "nodeKind" if *o == format!("<{SH}IRI>") => Rule::IsIri,
            "lessThanOrEquals" => Rule::LessThanOrEquals(o.clone()),
            "disjoint" => Rule::Disjoint(o.clone()),
            "property" => Rule::Property(inner(o)?),
            "not" => Rule::Not(inner(o)?),
            "or" => Rule::Or(list(g, o)?.iter().map(|n| inner(n)).collect::<Result<_, _>>()?),
            other => return Err(format!("{name}: sh:{other} is not supported")),
        };
        s.rules.push(rule);
    }
    if s.rules.is_empty() {
        return Err(format!("{name} has a part without a rule"));
    }
    Ok(s)
}

fn list(g: &Graph, head: &str) -> Result<Vec<String>, String> {
    let (mut at, mut items) = (head.to_string(), vec![]);
    while at != format!("<{RDF}nil>") {
        let one = |p: &str| g.objects(&at, &format!("<{RDF}{p}>")).next().cloned().ok_or("a list is broken");
        let (item, next) = (one("first")?, one("rest")?);
        items.push(item);
        at = next;
        if items.len() > 100 {
            return Err("a list does not end".into());
        }
    }
    Ok(items)
}

impl Shape {
    /// Checks each of these nodes that the shape is meant for.
    pub fn check(&self, g: &Graph, nodes: &BTreeSet<String>) -> Vec<Violation> {
        let mine = nodes.iter().filter(|n| self.targets.iter().any(|t| g.has(n, TYPE, t)));
        mine.flat_map(|n| self.violations(g, n)).collect()
    }

    fn violations(&self, g: &Graph, node: &str) -> Vec<Violation> {
        // A shape with a path looks at the values, one without at the node itself.
        let values: Vec<&str> = match &self.path {
            Some(p) => g.objects(node, p).map(String::as_str).collect(),
            None => vec![node],
        };
        let mut found = vec![];
        for rule in &self.rules {
            let (ok, component) = match rule {
                Rule::MinCount(n) => (values.len() >= *n, "MinCountConstraintComponent"),
                Rule::MaxCount(n) => (values.len() <= *n, "MaxCountConstraintComponent"),
                Rule::MinInclusive(n) => (values.iter().all(|v| number(v).is_some_and(|v| v >= *n)), "MinInclusiveConstraintComponent"),
                Rule::MaxInclusive(n) => (values.iter().all(|v| number(v).is_some_and(|v| v <= *n)), "MaxInclusiveConstraintComponent"),
                Rule::Class(c) => (values.iter().all(|v| g.has(v, TYPE, c)), "ClassConstraintComponent"),
                Rule::IsIri => (values.iter().all(|v| v.starts_with('<')), "NodeKindConstraintComponent"),
                Rule::HasValue(v) => (values.contains(&v.as_str()), "HasValueConstraintComponent"),
                Rule::LessThanOrEquals(p) => {
                    let ok = values.iter().all(|a| g.objects(node, p).all(|b| number(a).zip(number(b)).is_some_and(|(a, b)| a <= b)));
                    (ok, "LessThanOrEqualsConstraintComponent")
                }
                Rule::Disjoint(p) => (!values.iter().any(|v| g.has(node, p, v)), "DisjointConstraintComponent"),
                Rule::Not(s) => (values.iter().all(|v| !s.violations(g, v).is_empty()), "NotConstraintComponent"),
                Rule::Or(all) => (values.iter().all(|v| all.iter().any(|s| s.violations(g, v).is_empty())), "OrConstraintComponent"),
                Rule::Property(s) => {
                    found.extend(values.iter().flat_map(|v| s.violations(g, v)));
                    continue;
                }
            };
            if !ok {
                let message = self.message.clone().unwrap_or_else(|| format!("{component} of {}", self.name));
                found.push(Violation { node: node.into(), path: self.path.clone(), shape: self.name.clone(), component, message });
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{arv, turtle};

    const PREFIX: &str = "@prefix a: <https://arivien.local/ns#> . @prefix sh: <http://www.w3.org/ns/shacl#> . ";

    fn shapes(text: &str) -> Result<Vec<Shape>, String> {
        read(turtle(&format!("{PREFIX}{text}"))?)
    }

    fn conforms(rule: &str, data: &str) -> bool {
        let mut g = Graph::default();
        g.add(turtle(&format!("{PREFIX}{data}")).unwrap());
        let shape = &shapes(&format!("a:S a sh:NodeShape ; sh:targetClass a:T ; {rule} .")).unwrap()[0];
        shape.check(&g, &[arv("x")].into()).is_empty()
    }

    #[test]
    fn each_constraint_accepts_and_refuses() {
        for (rule, good, bad) in [
            ("sh:property [ sh:path a:p ; sh:minCount 1 ]", "a:p 1", "a:q 1"),
            ("sh:property [ sh:path a:p ; sh:maxCount 1 ]", "a:p 1", "a:p 1, 2"),
            ("sh:property [ sh:path a:p ; sh:minInclusive 0.5 ]", "a:p 0.5", "a:p 4.9E-1"),
            ("sh:property [ sh:path a:p ; sh:minInclusive 0.5 ]", "a:p 1", "a:p \"high\""),
            ("sh:property [ sh:path a:p ; sh:maxInclusive 5 ]", "a:p 5.0", "a:p 5.1"),
            ("sh:property [ sh:path a:p ; sh:class a:C ]", "a:p a:c", "a:p a:d"),
            ("sh:property [ sh:path a:p ; sh:hasValue true ]", "a:p true", "a:p false"),
            ("sh:property [ sh:path a:p ; sh:nodeKind sh:IRI ]", "a:p a:c", "a:p \"c\""),
            ("sh:property [ sh:path a:p ; sh:not [ sh:class a:C ] ]", "a:p a:d, a:e", "a:p a:d, a:c"),
            ("sh:property [ sh:path a:p ; sh:lessThanOrEquals a:q ]", "a:p 1 ; a:q 1.0", "a:p 2 ; a:q 1"),
            ("sh:property [ sh:path a:p ; sh:disjoint a:q ]", "a:p a:c ; a:q a:d", "a:p a:c ; a:q a:c, a:d"),
            ("sh:not [ sh:path a:p ; sh:class a:C ]", "a:p a:d", "a:p a:c"),
            ("sh:or ( [ sh:path a:p ; sh:minCount 1 ] [ sh:path a:q ; sh:minCount 1 ] )", "a:q 1", "a:r 1"),
        ] {
            let data = |x: &str| format!("a:c a a:C . a:x a a:T ; {x} .");
            assert!(conforms(rule, &data(good)) && !conforms(rule, &data(bad)), "{rule}");
        }
    }

    #[test]
    fn an_unknown_constraint_is_refused() {
        for bad in [
            "sh:property [ sh:path a:p ; sh:pattern \"x\" ]",
            "sh:closed true",
            "sh:property [ sh:path a:p ; sh:nodeKind sh:Literal ]",
            "sh:property [ sh:path [ sh:inversePath a:p ] ; sh:minCount 1 ]",
            "sh:property [ sh:path a:p ]",
        ] {
            assert!(shapes(&format!("a:S a sh:NodeShape ; sh:targetClass a:T ; {bad} .")).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_shape_without_a_target_is_refused() {
        assert!(shapes("a:S a sh:NodeShape ; sh:property [ sh:path a:p ; sh:minCount 1 ] .").is_err());
    }
}
