package arivien_test

import rego.v1

calm(event_type) := {"event_type": event_type, "escalation_reasons": [], "actions_awaiting_approval": []}

test_reading_is_allowed if data.arivien.tools.verdict == "allow" with input as {"tool": "zone_history"}

test_a_ticket_needs_approval if data.arivien.tools.verdict == "needs_approval" with input as {"tool": "create_ticket"}

test_critical_is_denied if data.arivien.tools.verdict == "deny" with input as {"tool": "unlock_door"}

test_unknown_is_denied if data.arivien.tools.verdict == "deny" with input as {"tool": "shell"}

test_high_risk_needs_a_person if data.arivien.approval.required with input as calm("unauthorized_presence")

test_low_risk_does_not if not data.arivien.approval.required with input as calm("vehicle_dwell")

ask(own, wanted, corpora) := {"own_site": own, "requested_site": wanted, "corpora": corpora}

test_own_site_may_be_searched if data.arivien.retrieval.allow with input as ask("main", "main", ["event"])

test_another_site_may_not if not data.arivien.retrieval.allow with input as ask("main", "berlin", ["event"])

test_raw_messages_are_not_a_source if not data.arivien.retrieval.allow with input as ask("main", "main", ["event", "raw"])

test_a_question_without_a_site_is_refused if not data.arivien.retrieval.allow with input as ask("", "", ["event"])

test_a_service_may_ask if data.system.authz.allow with input as {"method": "POST", "path": ["v1", "data", "arivien", "tools", "verdict"]}

test_nobody_changes_a_rule if not data.system.authz.allow with input as {"method": "PUT", "path": ["v1", "policies", "x"]}

test_nobody_changes_the_list if not data.system.authz.allow with input as {"method": "PATCH", "path": ["v1", "data", "arivien"]}

stamp(zones) := {"semantics_version": sprintf("%s;thresholds-1.1.0+min_duration_s=3;events-1.1.0;glossary-1.1.0", [zones])}

test_known_definitions_fit if data.arivien.semantics.fits with input as stamp("zones-1.9.0")

test_a_new_main_version_does_not_fit if not data.arivien.semantics.fits with input as stamp("zones-2.0.0")

test_a_missing_part_does_not_fit if not data.arivien.semantics.fits with input as {"semantics_version": "zones-1.1.0"}

test_no_version_does_not_fit if not data.arivien.semantics.fits with input as {}

test_missing_input_needs_a_person if data.arivien.approval.required with input as {}
