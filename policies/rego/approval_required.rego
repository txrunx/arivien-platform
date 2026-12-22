# Must a person decide? input: event_type, escalation_reasons, actions_awaiting_approval
package arivien.approval

import rego.v1

# Missing input also means: yes.
default required := true

required := false if {
	not input.event_type in data.high_risk_events
	input.escalation_reasons == []
	input.actions_awaiting_approval == []
}
