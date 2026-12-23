# Who may do what with OPA itself. Services ask questions. Nobody changes a rule over
# the network: rules come from the files only.
package system.authz

import rego.v1

default allow := false

allow if {
	input.method == "POST"
	array.slice(input.path, 0, 3) == ["v1", "data", "arivien"]
}

allow if {
	input.method == "GET"
	input.path == ["health"]
}
