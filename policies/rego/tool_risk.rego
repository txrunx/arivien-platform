# May the agent use this tool? input: {"tool": "zone_history"}
# The harness asks this at run time. It also reads the same list by itself, and the
# stricter answer counts, so an OPA with an old list cannot allow more.
package arivien.tools

import rego.v1

# Unknown and CRITICAL tools end here.
default verdict := "deny"

verdict := "allow" if data.tools[input.tool] in {"READ", "WRITE"}

verdict := "needs_approval" if data.tools[input.tool] == "EXECUTE"
