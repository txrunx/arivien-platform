"""Writes tests/golden-set/generated.jsonl: 182 camera events with the result we expect.

    python tests/golden-set/generate.py

The table ZONES and the limits below are written by hand from the site rules. They are not
read from ./semantics on purpose: a wrong change there must make the test fail. The 18
special cases, such as an object that Frigate takes back, are in events.jsonl.
"""
import datetime, itertools, json, pathlib

IST = datetime.timezone(datetime.timedelta(hours=5, minutes=30))
NOON = datetime.datetime(2026, 12, 22, 12, 0, tzinfo=IST).timestamp()   # Tuesday, shop open
NIGHT = datetime.datetime(2026, 12, 22, 2, 0, tzinfo=IST).timestamp()   # Tuesday, shop closed
SUNDAY = datetime.datetime(2026, 12, 20, 12, 0, tzinfo=IST).timestamp()  # Sunday, shop closed

PERSON_ALERT = {  # zone: (event, seconds it needs, score it needs, a person must answer)
    "after_hours": ("unauthorized_presence", 5, 0.65, True),
    "stock_room": ("unauthorized_presence", 5, 0.65, True),
    "shop_floor": ("unauthorized_presence", 5, 0.65, True),      # only while it is closed
    "high_value_aisle": ("potential_concealment", 45, 0.75, True),
    "entrance": ("loitering", 120, 0.60, False),
    "loading_dock": ("loitering", 120, 0.60, False),
}
VEHICLES, OTHERS = ["car", "truck", "bus"], ["dog", "cat", "bicycle", "bird", "umbrella"]


def expected(label, zone, seconds, score, start):
    """(event type, decision, a person must answer)"""
    closed = zone != "shop_floor" or start != NOON
    if label == "person" and zone in PERSON_ALERT and closed:
        event, needs, sure, asks = PERSON_ALERT[zone]
        restricted = event == "unauthorized_presence"
        if seconds >= needs and score >= sure:
            return event, "pass", asks
        if restricted and seconds < needs and score >= sure:
            return event, "abstain", None  # gone before anybody could tell what it was
        # Being in a closed area has its name at once. The others get it after their time.
        return (event if restricted or seconds >= needs else "person_presence"), "suppress", None
    if label == "person":
        return "person_presence", "suppress", None
    if label in VEHICLES and zone == "loading_dock" and seconds >= 30:
        return "vehicle_dwell", ("pass" if score >= 0.60 else "suppress"), (False if score >= 0.60 else None)
    return "unclassified", "suppress", None


def case(number, label, zone, seconds, score, start):
    event, decision, asks = expected(label, zone, seconds, score, start)

    def message(kind, at):
        after = {"id": f"{start:.1f}-g{number}", "camera": "dock", "label": label, "sub_label": None, "top_score": score, "false_positive": False,
                 "start_time": start, "frame_time": start + at, "end_time": start + at if kind == "end" else None,
                 "current_zones": [zone] if zone else [], "entered_zones": [zone] if zone else [], "has_snapshot": True}
        return {"type": kind, "before": {}, "after": after}

    when = {NOON: "noon", NIGHT: "night", SUNDAY: "sunday"}[start]
    return {"name": f"g{number:03}_{label}_{zone or 'no_zone'}_{seconds}s_{score}_{when}", "expected_event_type": event, "expected_decision": decision,
            "expected_approval": asks, "messages": [message("new", 0), message("update", seconds / 2), message("end", seconds)]}


wanted = []
for zone, (_, needs, sure, _) in PERSON_ALERT.items():
    for start in (NOON, NIGHT, SUNDAY):
        # Just below and just above each limit, and far above.
        wanted += [("person", zone, s, p, start) for s, p in itertools.product((needs - 1, needs, needs * 4), (round(sure - 0.01, 2), sure))]
wanted += [("person", None, s, 0.9, NIGHT) for s in (3, 60, 600)]
wanted += [(v, "loading_dock", s, p, NOON) for v in VEHICLES for s in (29, 30, 300) for p in (0.59, 0.60)]
wanted += [(v, z, 300, 0.9, NIGHT) for v in VEHICLES for z in ("after_hours", "entrance", "stock_room")]
wanted += [(o, z, s, 0.95, NIGHT) for o in OTHERS for z in ("after_hours", "high_value_aisle", "entrance", "loading_dock") for s in (10, 200)]
wanted += [(o, None, 60, 0.95, NOON) for o in ("dog", "bird", "car", "bicycle")]
assert len(wanted) == len(set(wanted)) == 182, len(wanted)
lines = [json.dumps(case(i + 1, *w)) for i, w in enumerate(wanted)]
pathlib.Path(__file__).with_name("generated.jsonl").write_text("\n".join(lines) + "\n", newline="\n")
print(len(lines), "cases")
