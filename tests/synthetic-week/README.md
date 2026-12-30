# A made-up week

A plant that does not exist, 24 to 30 December 2026: 4 cameras, 7 areas, visits on normal days and
at every limit (4.9 s and 5.0 s, closing time, a holiday, a message sent twice, an unreadable one).

| File | What it is |
|---|---|
| `site.json` | What somebody would enter on the settings page |
| `events.jsonl` | Messages as Frigate sends them |
| `expected.json` | What must come out of each visit. Worked out from the documents by a separate program |

`crates/settings/tests/week.rs` sends the week through settings, normalizer, rules, shapes, Hermes with
a pretend model, the search index and the page Ask. It runs with `cargo test`.
