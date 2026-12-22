package arivien_test

import rego.v1

calm(event_type) := {"event_type": event_type, "escalation_reasons": [], "actions_awaiting_approval": []}

test_reading_is_allowed if data.arivien.tools.verdict == "allow" with input as {"tool": "zone_history"}

test_a_ticket_needs_approval if data.arivien.tools.verdict == "needs_approval" with input as {"tool": "create_ticket"}

test_critical_is_denied if data.arivien.tools.verdict == "deny" with input as {"tool": "unlock_door"}

test_unknown_is_denied if data.arivien.tools.verdict == "deny" with input as {"tool": "shell"}

test_high_risk_needs_a_person if data.arivien.approval.required with input as calm("unauthorized_presence")

test_low_risk_does_not if not data.arivien.approval.required with input as calm("vehicle_dwell")

test_missing_input_needs_a_person if data.arivien.approval.required with input as {}
