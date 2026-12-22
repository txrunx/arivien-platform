# May the agent use this tool? input: {"tool": "zone_history"}
# The same answers come from crates/harness/src/policy.rs in v0.1, from the same
# list (policies/policy.json). SEAM: later the harness asks OPA at request time.
package arivien.tools

import rego.v1

# Unknown and CRITICAL tools end here.
default verdict := "deny"

verdict := "allow" if data.tools[input.tool] in {"READ", "WRITE"}

verdict := "needs_approval" if data.tools[input.tool] == "EXECUTE"
