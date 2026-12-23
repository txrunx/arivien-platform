# Were these rules written for the business definitions that judged the event?
# input: {"semantics_version": "zones-1.1.0;thresholds-1.1.0;events-1.1.0;glossary-1.1.0"}
# policy.json names the main version of each file. A new main version means that words or
# zones got another meaning, so somebody has to read the policy again. Until then a person
# decides about every alert.
package arivien.semantics

import rego.v1

default fits := false

major[name] := to_number(number) if {
	some part in split(input.semantics_version, ";")
	[[_, name, number]] := regex.find_all_string_submatch_n(`^([a-z]+)-(\d+)\.`, part, 1)
}

fits if {
	count(data.semantics) > 0
	every name, wanted in data.semantics { major[name] == wanted }
}
