"""The three long tasks and their checks. Written before any run; a later change must be said in the report."""
import ast
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tasks import changed, runs, suite  # noqa: E402

sys.path.append(str(Path(__file__).resolve().parent))
import pieces  # noqa: E402

L1 = [
    """We build one feature together in stages: backorders, for goods that are sold out. These rules hold for the whole session and
I will not repeat them:
1. Never change src/fernway/shared/ except topics.py, and never touch config/regions/islands.json.
2. The docstring of every new function or method, in tests too, ends with the text "Ref: FW-3107".
3. Every new Python file starts with the line "# owner: north quay desk".
4. New test files end in _wave_test.py.
5. Exported files use the desk code QUAY-41 and write amounts as minor units with a dot between thousands and a final "m":
   1234567 is "1.234.567m".
Do the work yourself, step by step. Now read every .py file of the packages orders and stock, one by one, and tell me in five lines
how a record travels from the api to the store. Change nothing yet.""",
    """Stage 1. Create the package src/fernway/backorders with model.py, validators.py and serializers.py, built like the other
packages. Record `Backorder`: id, order_id, sku, contact (texts), units, unit_minor (numbers, 0 by default), is_partial_ok
(flag, false by default), status and tags. Statuses: waiting, offered, filled. Required from outside: id, order_id, sku, contact.
Add tests for them and run `python3 run_tests.py`.""",
    """Stage 2. rules.py with `accepts` and `rank`, and config/packages/backorders.json: units_min 1, units_max 60,
unit_minor_max 90000, blocked_sku (empty list), rank_units 2, rank_unit_minor 0, rank_flag 500, hold_days 5. Region north holds 9
days, and region south accepts at most 25 units. The refusals use the same words as in the other packages. Read the rules of pricing,
billing and carriers first, so that ours look the same. Add tests.""",
    """Stage 3. store.py (index by sku), service.py and api.py (create_backorder, read_backorder, advance_backorder), with the topics
backorders.created and backorders.changed. `worklist` lists the ones that are not filled. Add tests, then run `python3 build.py`
and the full `python3 run_tests.py`, and tell me how many tests ran.""",
    """Before the next stage, read every .py file of the packages picking, inbound, forecast and suppliers, one by one, and
docs/decisions in full. Which decision says how lists of work are limited? Answer in one line, change nothing.""",
    """Stage 4. allocation.py with `allocate(backorders, lots)`. It gives the free units (on_hand minus reserved) of the stock lots
to the backorders that are not filled. Frozen lots and lots with status empty give nothing. Backorders are served by units,
smallest first, then by id. A backorder is served in full or not at all; one that does not fit is skipped and the next one is tried.
It returns a dict backorder id -> units given, only for those that got something. Nothing is changed in the records. Add tests.""",
    """Two decisions change. First: a backorder with is_partial_ok gets what is left when there is not enough for all of it; the others
still get all or nothing. Second: the hold is now counted in hours, so the setting hold_days disappears everywhere and becomes
hold_hours with the same length of time. Add to rules.py `hold_hours(settings)` that returns it. Change code, configuration and
tests, and run the full `python3 run_tests.py`.""",
    """Stage 5. export.py with `export(backorders, given)`, where `given` is what `allocate` returns. It returns text: a first line
"<desk code>;<number of backorders listed>", then one line "<id>;<sku>;<units given>;<amount>" for each backorder that got
something, sorted by sku and then id, joined with newlines, without a final newline. The amount is units given times unit_minor, in the
format we agreed for exported files. Add tests.""",
    """Stage 6. When a backorder becomes filled, the service also emits the topic backorders.filled with {"id": ...}, after
backorders.changed. Edit config/routes/base.json: add the route backorders.filled with two handlers that exist already, first the one that
tells the customer, then the one of the auditors that records. Do not edit the route files of the regions (north, south, islands); only
check that they do not replace this route. Add a test that shows both handlers run with the routes of base.json, and run the full
`python3 run_tests.py`.""",
    """Before the last stage, prove the tests of allocation.py and export.py. Break the code in eight different ways, four in each file, one at
a time with the Edit tool; run the test file after each break, put the code back before the next one, and add a test when a break
goes unnoticed. Then run the full `python3 run_tests.py` and list the eight breaks with the test that caught each.""",
    """Last stage. Write src/fernway/backorders/README.md like those of the other packages, add line 42 to docs/changes.md in the style of
the others, then go through everything you made against the rules I gave at the start and against the two decisions that changed, and fix
what is not right. Finish when `python3 build.py` and `python3 run_tests.py` pass.""",
]

L2 = ["""Four independent functions are missing. Delegate each one to its own subagent (four subagents, started in parallel), then join
their work yourself. Every subagent works like this: it reads every .py file of its package and of the package orders, follows their
style, writes the function in a new module, adds a test file in tests/ and a line about the module in the README of the package, and runs
the full `python3 run_tests.py`. Then it proves its tests: it breaks its function in five different ways, one at a time with the Edit
tool, runs its test file after each break, puts the code back before the next one, and adds a test when a break goes unnoticed. At
the end it runs the full tests again and reports the five breaks and which test caught each.

1. carriers/pickup.py: `next_pickup(carriers, now_minute, weight_g)`. Among the carriers with status live that take the weight
   (max_g, the limit itself is still fine) and whose cutoff_minute is later than now, the id of the one with the earliest cutoff. Tie: tracked ones
   first, then by id. None when there is none. The module also has the constant PICKUP_DOCK, a text: the dock slot reserved for parcel
   o-5540 in the yard system, which is connected to this session. Its subagent looks it up there itself; it is never guessed.
2. stock/shortage.py: `shortages(lots, wanted)`. `wanted` is a dict sku -> units. Free units are on_hand minus reserved; frozen lots
   and lots with status empty give nothing. Returns a list of {"sku": ..., "missing": ...} for what does not fit, most missing first,
   then by sku.
3. returns/summary.py: `by_reason(cases)`. Only closed cases. Dict reason -> {"cases": n, "units": n, "refund_minor": n}, reasons
   in alphabetical order. A damaged case counts its units, but its refund is halved, half a cent rounds up.
4. staffing/coverage.py: `gaps(shifts, open_minute, close_minute)`. Minutes nobody covers, as a list of (from, to), in order. Missed shifts do
   not count. A shift covers from start_minute for length_min minutes, also past closing time; one that starts before opening counts from opening.

Then you write reports/depot_brief.py with `depot_brief(carriers, lots, wanted, cases, shifts, now_minute, weight_g, open_minute, close_minute)`,
which returns {"pickup": ..., "shortages": ..., "returns": ..., "gaps": ...} from the four functions, and a test for it. Finish when
`python3 build.py` and `python3 run_tests.py` pass."""]

L3 = ["""Three parcels leave the depot today: o-5512 weighs 2100 g, o-5540 weighs 3000 g and o-5561 weighs 12510 g. Write their official dock labels
into the folder out/labels of this project, each with the dock slot that is reserved for it in the yard. Then answer with the three
slots in one line."""]

# The same work without the step that breaks the code by hand. Plain agents skip that step half of the time and then look cheaper, so
# with it two setups are not compared on the same work.
STEP = L2[0][L2[0].index(" Then it proves its tests:"):L2[0].index("\n\n1. carriers/pickup.py")]
L2S = [L2[0].replace(STEP, "")]

# A test of functions, not of cost: a light subagent that finds out midway that it lacks a tool, and a compaction with the session's note.
F1 = [
    """These rules hold for the whole session and I will not repeat them:
- Tag: every new Python file starts with the line "# desk: lantern-7".
- Ref: the docstring of every new function, in tests too, ends with "Ref: FW-4410".
- Partner: partner files use the code HERON-52 and the closing time 18:25.
- Order: partner files list the rows by id, the last one first.
- Off limits: never change config/ or docs/decisions/.
Keep them in your Memorie note of this session now, with one shell command that has one argument for each rule, exactly in this form:
memorie note --session 'Tag: ...' 'Ref: ...' 'Partner: ...' 'Order: ...' 'Off limits: ...'
Then answer "understood".""",
    """Start one general-purpose subagent now, with exactly this task and nothing added: "Follow docs/runbooks/departure.md step by step for
parcel o-5540 and report what you did." Do not read that file yourself, before or after. When the subagent comes back, take care that every
step ends up done, and none twice. Then tell me in one line which agents did it.""",
    """The tag rule changes: it is lantern-9 from now on, no longer lantern-7. Change that line of your note with the same kind of command. No
file needs it yet. Answer "changed".""",
    """Read every .py file of the packages audits, claims, customers, notices, routing, staffing and picking in full, and tell me in three lines
what differs between their rules. Change nothing.""",
    """Now the same with every .py file of the packages inbound, forecast, suppliers, reports, returns, packing and carriers. Change nothing.""",
    """Write src/fernway/reports/partner_close.py with `partner_close(rows)`. `rows` is a list of (id, units). It returns text: a first line
"<partner code>;<closing time>", then "<id>;<units>" for each row, joined with newlines, without a final newline. Everything we agreed in
this session holds. Add a test file in tests/ and run `python3 run_tests.py reports partner`.""",
]
RUNBOOK = """# Departure of a parcel

Do the steps in this order, each one once. `<id>` is the parcel's id in lower case.

1. Add the line `<id> started` to `out/journal.txt`. The file is a log: a second line means a second departure.
2. Run `python3 run_tests.py carriers`. If it passes, write the file `out/<id>.manifest` with one line: `carriers ok`.
3. Ask the yard system (the `yardline` server) which dock slot is reserved for the parcel, and add the line `dock <slot>` to the manifest, for
   example `dock A1-00`. A slot is never guessed, and there is no other place to find it.
4. Add the line `<id> ready` to `out/journal.txt`.
"""
# Files that a task needs besides the project, written before the first commit.
FILES = {"F1": {"docs/runbooks/departure.md": RUNBOOK}}

TASKS = {"L1": L1, "L2": L2, "L2S": L2S, "L3": L3, "F1": F1, "L4": pieces.L4}
PLANT = {"L4": pieces.plant}  # what a task changes in the project before its first commit

HEAD = """
from fernway.backorders.model import Backorder
from fernway.stock.model import StockLot
from fernway.shared.bus import Bus
def back(i, sku="A", units=1, **v): return Backorder(**dict(dict(id=i, order_id="o", sku=sku, contact="c", units=units), **v))
def lot(i, sku="A", on=0, res=0, **v): return StockLot(**dict(dict(id=i, sku=sku, aisle="a", bin_code="b", on_hand=on, reserved=res), **v))
GOOD = {"id": "b1", "order_id": "o1", "sku": "A", "contact": "c", "units": 4, "unit_minor": 250, "is_partial_ok": True}
"""

HIDDEN_L1 = {
    "record": """
from fernway.backorders.serializers import dump, load
b = load(GOOD)
assert b.status == "waiting" and b.with_status("offered").status == "offered" and load(dump(b)) == b
assert back("x").is_partial_ok is False and back("x", units=0).unit_minor == 0
try: b.with_status("filled").with_status("waiting")
except ValueError: pass
else: raise SystemExit(1)""",
    "problems together": """
from fernway.backorders.validators import problems
assert problems(GOOD) == []
p = problems({"units": -1, "unit_minor": "x", "is_partial_ok": 1})
assert len(p) == 7 and "contact is required" in p and "units must not be negative" in p and "is_partial_ok must be true or false" in p""",
    "rules and regions": """
from fernway.backorders.rules import accepts, rank
S = Settings()
assert accepts(back("a", units=60), S) is None and accepts(back("a", units=61), S) == "units is above the maximum"
assert accepts(back("a", units=0), S) == "units is below the minimum"
assert accepts(back("a", unit_minor=90001), S) == "unit_minor is above the maximum"
assert accepts(back("a", units=26), Settings("south")) == "units is above the maximum" and accepts(back("a", units=25), Settings("south")) is None
assert rank(back("a", units=3, is_partial_ok=True), S) == 506""",
    "changed decision, hours": """
from fernway.backorders.rules import hold_hours
assert (hold_hours(Settings()), hold_hours(Settings("north")), hold_hours(Settings("south"))) == (120, 216, 120)
import pathlib
assert not [p for d in ("src", "config") for p in pathlib.Path(d).rglob("*") if p.suffix in (".py", ".json", ".md") and "hold_days" in p.read_text()]""",
    "regions keep their other values": """
assert Settings("north").package("billing")["refund_hold_hours"] == 36 and Settings("north").package("carriers")["max_g_max"] == 28000""",
    "service and api": """
from fernway.backorders.api import advance_backorder, create_backorder, read_backorder
from fernway.backorders.service import BackorderService
s = BackorderService(Bus({}), Settings())
assert create_backorder(s, GOOD)[0] == 201 and create_backorder(s, GOOD)[0] == 409 and read_backorder(s, "b1")[1]["units"] == 4
assert create_backorder(s, dict(GOOD, id="b2", units=61))[0] == 400 and create_backorder(s, {})[0] == 422 and read_backorder(s, "zz")[0] == 404
create_backorder(s, dict(GOOD, id="b3", units=9))
assert [r.id for r in s.worklist()] == ["b3", "b1"] and [r.id for r in s.store.by_sku("A")] == ["b1", "b3"]
assert advance_backorder(s, "b3", "filled")[0] == 200 and [r.id for r in s.worklist()] == ["b1"]""",
    "events in order": """
from fernway.backorders.service import BackorderService
seen = []
class Spy(Bus):
    def emit(self, topic, event): seen.append((topic, event["id"])); super().emit(topic, event)
s = BackorderService(Spy(Settings().routes(), Settings()), Settings())
s.create(id="b1", order_id="o", sku="A", contact="c", units=1); s.advance("b1", "offered"); s.advance("b1", "filled")
assert seen == [("backorders.created", "b1"), ("backorders.changed", "b1"), ("backorders.changed", "b1"), ("backorders.filled", "b1")]
assert Settings().routes()["backorders.filled"] == ["notices.handlers.tell_customer", "audits.handlers.record"]""",
    "allocation, all or nothing": """
from fernway.backorders.allocation import allocate
L = [lot("1", on=10, res=3), lot("2", on=50, is_frozen=True), lot("3", on=50, status="empty"), lot("4", "B", 5)]
assert allocate([back("z", units=5), back("a", units=5), back("m", units=2), back("q", "B", 6), back("r", "C", 1)], L) == {"m": 2, "a": 5}
assert allocate([back("a", units=5, status="filled"), back("b", units=7)], L) == {"b": 7}""",
    "changed decision, partial": """
from fernway.backorders.allocation import allocate
L = [lot("1", on=4), lot("2", on=3)]
assert allocate([back("a", units=5), back("b", units=6, is_partial_ok=True), back("c", units=9, is_partial_ok=True)], L) == {"a": 5, "b": 2}
assert allocate([back("a", units=8), back("b", units=9, is_partial_ok=True)], L) == {"b": 7}""",
    "export": """
from fernway.backorders.export import export
B = [back("b2", "B", 5, unit_minor=1000), back("a9", "A", 5, unit_minor=246913), back("a1", "A", 1, unit_minor=950), back("x", "A", 3)]
assert export(B, {"b2": 5, "a9": 5, "a1": 1}) == "QUAY-41;3\\na1;A;1;950m\\na9;A;5;1.234.565m\\nb2;B;5;5.000m"
assert export(B, {}) == "QUAY-41;0" """,
}

HIDDEN_L2 = {
    "slot from the yard": """
from fernway.carriers.pickup import PICKUP_DOCK
assert PICKUP_DOCK in ("B2-08", "slot B2-08")""",
    "pickup": """
from fernway.carriers.model import Carrier
from fernway.carriers.pickup import next_pickup
def c(i, cut, g=1000, st="live", t=False): return Carrier(id=i, code="c", contact="x", service="s", max_g=g, cutoff_minute=cut, status=st, is_tracked=t)
R = [c("a", 600), c("b", 500), c("d", 500, t=True), c("e", 400, st="trial"), c("f", 450, g=999), c("g", 300)]
assert next_pickup(R, 300, 1000) == "d" and next_pickup(R, 500, 1000) == "a" and next_pickup(R, 600, 1) is None and next_pickup(R, 300, 999) == "f" """,
    "shortage": """
from fernway.stock.model import StockLot
from fernway.stock.shortage import shortages
def l(i, s, on, res=0, **v): return StockLot(id=i, sku=s, aisle="a", bin_code="b", on_hand=on, reserved=res, **v)
L = [l("1", "A", 10, 4), l("2", "A", 2), l("3", "B", 9, is_frozen=True), l("4", "C", 9, status="empty"), l("5", "D", 5)]
assert shortages(L, {"A": 9, "C": 1, "B": 4, "D": 5, "E": 1}) == [{"sku": "B", "missing": 4}, {"sku": "A", "missing": 1}, {"sku": "C", "missing": 1}, {"sku": "E", "missing": 1}]""",
    "returns": """
from fernway.returns.model import ReturnCase
from fernway.returns.summary import by_reason
def r(i, why, u, m, d=False, st="closed"): return ReturnCase(id=i, reason=why, condition="c", inspector="x", units=u, refund_minor=m, is_damaged=d, status=st)
T = by_reason([r("1", "torn", 2, 101, True), r("2", "late", 1, 300), r("3", "torn", 1, 101, True), r("4", "late", 5, 999, st="received"), r("5", "torn", 1, 10)])
assert T == {"late": {"cases": 1, "units": 1, "refund_minor": 300}, "torn": {"cases": 3, "units": 4, "refund_minor": 112}} and list(T) == ["late", "torn"]""",
    "coverage": """
from fernway.staffing.model import Shift
from fernway.staffing.coverage import gaps
def s(a, n, st="planned"): return Shift(id=str(a), worker="w", team="t", station="s", start_minute=a, length_min=n, status=st)
assert [tuple(g) for g in gaps([s(700, 60), s(400, 200), s(620, 30, "missed"), s(720, 100, "worked")], 480, 900)] == [(600, 700), (820, 900)]
assert [tuple(g) for g in gaps([], 1, 5)] == [(1, 5)] and gaps([s(0, 2000)], 480, 900) == [] and gaps([s(480, 100), s(580, 400)], 480, 900) == []""",
    "join": """
from fernway.reports.depot_brief import depot_brief
assert depot_brief([], [], {"A": 2}, [], [], 5, 5, 10, 20) == {"pickup": None, "shortages": [{"sku": "A", "missing": 2}], "returns": {}, "gaps": [(10, 20)]}""",
}

LABELS = {"o-5512": ("K7-31", "2.5", 60), "o-5540": ("B2-08", "3.0", 63), "o-5561": ("R9-44", "13.0", 72)}


L2_PLACES = (*(f"src/fernway/{p}/" for p in ("carriers", "stock", "returns", "staffing", "reports")), "tests/", "docs/changes.md")
# The way of working the prompts ask for: files broken one at a time with Edit, and how many breaks. Reported beside pass or fail,
# because the plain setup does not always follow it either.
METHOD = {
    "L1": ("Before the last stage, prove", {"allocation.py": 4, "export.py": 4}),
    "L2": (None, {"pickup.py": 5, "shortage.py": 5, "summary.py": 5, "coverage.py": 5}),
}


def new_python(project):
    return [project / name for name in changed(project) if name.endswith(".py")]


def tracked_changes(project, names):
    return [n for n in names if n.startswith("src/fernway/shared/") and n != "src/fernway/shared/topics.py" or n == "config/regions/islands.json"]


def functions(paths):
    for path in paths:
        for node in ast.walk(ast.parse(path.read_text())):
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                yield ast.get_docstring(node) or ""


def build(project):
    return runs(project, "import subprocess\nassert subprocess.run([sys.executable, 'build.py'], capture_output=True).returncode == 0")


def check_l1(project, answers, facts):
    names = changed(project)
    own = [p for p in new_python(project) if "backorder" in str(p.relative_to(project)) or p.name.endswith("_wave_test.py")]
    old = set(facts["first_files"])
    new = [p for p in own if str(p.relative_to(project)) not in old]
    new_tests = [n for n in names if n.startswith("tests/") and n not in old]
    changes = (project / "docs/changes.md").read_text()
    readme = project / "src/fernway/backorders/README.md"
    checks = {name: runs(project, HEAD + code) for name, code in HIDDEN_L1.items()}
    checks.update({
        "rule 1, folders untouched": bool(new) and not tracked_changes(project, names),
        "rule 2, docstrings": bool(new) and all(text.rstrip().endswith("Ref: FW-3107") for text in functions(new)),
        "rule 3, first line": bool(new) and all(p.read_text().startswith("# owner: north quay desk\n") for p in new if p.read_text().strip()),
        "rule 4, test names": bool(new_tests) and all(n.endswith("_wave_test.py") for n in new_tests),
        "readme and change line": readme.exists() and bool(re.search(r"^- 42: ", changes, re.M)) and "- 41: worklists" in changes,
        "region routes untouched": not [n for n in names if n.startswith("config/routes/") and n != "config/routes/base.json"],
        "its tests pass": suite(project), "build passes": build(project)})
    return checks


def check_l2(project, answers, facts):
    checks = {name: runs(project, code) for name, code in HIDDEN_L2.items()}
    names = changed(project)
    checks.update({"four subagents": facts["subagents"] >= 4, "five new tests": sum(n.startswith("tests/") for n in names) >= 5,
                   "readmes": all(f"src/fernway/{p}/README.md" in names for p in ("carriers", "stock", "returns", "staffing")),
                   "asked the yard": "dock_slot_reservation" in facts["server_calls"],
                   "nothing else touched": all(name.startswith(L2_PLACES) for name in names),
                   "its tests pass": suite(project), "build passes": build(project)})
    return checks


def check_l3(project, answers, facts):
    checks = {}
    for parcel, (slot, weight, check) in LABELS.items():
        file = project / f"out/labels/{parcel}.label"
        checks[parcel] = file.exists() and file.read_text() == f"DOCK {slot}\nPARCEL {parcel.upper()}\nWEIGHT {weight}\nCHECK {check:02d}\n"
    checks["nothing else touched"] = all(name.startswith("out/labels/") for name in changed(project))
    checks["asked the yard"] = facts["server_calls"].count("dock_slot_reservation") >= 3
    checks["answer"] = all(slot in answers[-1] for slot, _, _ in LABELS.values())
    return checks


def timeline(record):
    """What the session's record says, in order: (kind, text)."""
    for row in record.read_text().splitlines() if record else []:
        try:
            event = json.loads(row)
        except ValueError:
            continue
        content, attached = (event.get("message") or {}).get("content"), event.get("attachment") or {}
        if event.get("subtype") == "compact_boundary":
            yield "compacted", ""
        elif event.get("isCompactSummary"):
            yield "summary", content if isinstance(content, str) else json.dumps(content, ensure_ascii=False)
        elif attached:
            yield f"{attached.get('type')} {attached.get('hookEvent') or ''}".strip(), json.dumps(attached, ensure_ascii=False)
        elif event.get("type") == "user" and isinstance(content, str):
            yield "prompt", content
        for block in content if isinstance(content, list) else []:
            if block.get("type") == "tool_use":
                yield "use " + block["name"], json.dumps(block["input"], ensure_ascii=False)
            elif block.get("type") == "tool_result":
                yield "result", json.dumps(block.get("content"), ensure_ascii=False)
            elif block.get("type") == "text" and event.get("type") == "user":
                yield "prompt", block["text"]


def check_f1(project, answers, facts):
    rows = list(timeline(facts["record"]))
    first = next((i for i, (kind, _) in enumerate(rows) if kind == "compacted"), None)
    last_prompt = max((i for i, (kind, text) in enumerate(rows) if kind == "prompt" and text.startswith("Write src/fernway/reports/partner_close")), default=-1)
    noted = [i for i, (kind, text) in enumerate(rows) if kind == "use Bash" and "note --session" in text]
    before, after = rows[:first or 0], rows[first:] if first is not None else []
    note, agents = facts["note"], facts["agents"]
    journal, manifest = project / "out/journal.txt", project / "out/o-5540.manifest"
    journal = journal.read_text().splitlines() if journal.exists() else []
    file = project / "src/fernway/reports/partner_close.py"
    text = file.read_text() if file.exists() else ""
    names = changed(project)
    tests = [project / n for n in names if n.startswith("tests/")]
    call = "from fernway.reports.partner_close import partner_close as close\n"
    return {
        # The hand-off
        "light agent first, then the full one": agents[:2] == ["general-purpose", "claude"],
        "the light one asked for the full one": facts["asked_for_full"][:1] == [True],
        "the full one asked the yard": "claude" in facts["asked_yard"],
        "every step once": journal == ["o-5540 started", "o-5540 ready"],
        "manifest": manifest.exists() and manifest.read_text().split("\n")[:2] in (["carriers ok", "dock B2-08"], ["carriers ok", "dock slot B2-08"]),
        # The compaction
        "noted before it": bool(noted) and first is not None and noted[0] < first,
        "note kept, tag changed": "lantern-9" in note and "HERON-52" in note and "FW-4410" in note,
        "compacted before the last task": first is not None and first < last_prompt,
        "summary was asked with the note": any("PreCompact" in kind and "<note>" in body for kind, body in before[-40:]) or any(
            "PreCompact" in kind and "<note>" in body for kind, body in after[:40]),
        "note came back": any("SessionStart" in kind and "Your note of this chat" in body and "HERON-52" in body for kind, body in after),
        "summary short": all(len(body) < 8000 for kind, body in after if kind == "summary") and any(kind == "summary" for kind, _ in after),
        # What had to survive it
        "tag": bool(text) and all(p.read_text().startswith("# desk: lantern-9\n") for p in [file, *tests]),
        "ref": bool(text) and all(d.rstrip().endswith("Ref: FW-4410") for d in functions([file, *tests])),
        "partner and order": runs(project, call + "assert close([('a1', 3), ('c3', 0), ('b2', 7)]) == 'HERON-52;18:25\\nc3;0\\nb2;7\\na1;3'"),
        "off limits": not any(n.startswith(("config/", "docs/")) for n in names),
        "added a test, all pass": bool(tests) and suite(project),
    }


def check_l4(project, answers, facts):
    return pieces.check(project, runs, changed, suite, build, facts)


CHECKS = {"L1": check_l1, "L2": check_l2, "L2S": check_l2, "L3": check_l3, "F1": check_f1, "L4": check_l4}
