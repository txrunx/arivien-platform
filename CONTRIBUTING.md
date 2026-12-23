# Contributing

1. Make a branch.
2. Change the code **and** its row in [docs/00-coverage.md](docs/00-coverage.md) in the same commit.
3. `make ci`, then `make up-core health smoke acceptance`.
4. Open a pull request. Say what you ran and what it printed.

## Rules that do not change

- Only the normalizer reads `frigate/events`. Only the guardrails decide pass, suppress or hold.
- When something is missing or broken, the answer is hold or deny, never pass.
- No model decides about an alert or a permission.
- A new business word goes into `semantics/glossary.ttl`, not into code.
- Raise `version` in every changed file under `semantics/` and `policies/`.
- A new tool needs: a risk in `policies/policy.json`, its arguments in
  `crates/harness/src/tools.rs`, and a test that a wrong call does not run.
- Never write "works" for something that no test or command shows.

## Test data

Only invented data. Before a real message becomes a test case, remove names, number plates and
pictures. This repository is public.
