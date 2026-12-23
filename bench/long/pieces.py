"""L4: six pieces of work, one per package, for six subagents. Each piece is a queue of nine tickets that a tool of the project hands
out one at a time, so a piece is long for every setup and nobody can do it in one go."""
import base64
import json
import zlib
from pathlib import Path

# package: class, noun, function noun, service, index, texts, number 1, number 2, flag, statuses
AREAS = {
    "claims": ("Claim", "claim", "claim", "ClaimService", "carrier_ref evidence handler", "claimed_minor", "granted_minor", "is_disputed", "filed accepted rejected", "CL"),
    "inbound": ("Delivery", "delivery", "delivery", "DeliveryService", "dock driver seal_code", "pallets", "delay_min", "is_chilled", "announced docked unloaded", "IN"),
    "suppliers": ("Supplier", "supplier", "supplier", "SupplierService", "legal_name country buyer", "lead_days", "minimum_minor", "is_preferred", "asked approved dropped", "SU"),
    "staffing": ("Shift", "shift", "shift", "ShiftService", "worker team station", "start_minute", "length_min", "is_night", "planned worked missed", "ST"),
    "customers": ("Customer", "customer", "customer", "CustomerService", "full_name locale tier", "credit_minor", "order_count", "is_company", "new known blocked", "CU"),
    "audits": ("AuditEntry", "audit entry", "audit_entry", "AuditEntryService", "actor subject action", "sequence", "size_b", "is_sensitive", "kept archived", "AU"),
}


def words(package, text):
    cls, noun, call, service, texts, n1, n2, flag, statuses, ticket = AREAS[package]
    statuses = statuses.split()
    for name, value in {"pkg": package, "PKG": package.upper(), "cls": cls, "noun": noun, "call": call, "service": service, "ix": texts.split()[0],
                        "t2": texts.split()[1], "t3": texts.split()[2], "n1": n1, "n2": n2, "flag": flag, "first": statuses[0], "last": statuses[-1],
                        "statuses": ", ".join(statuses), "ticket": ticket}.items():
        text = text.replace(f"@{name}@", value)
    return text.replace("a audit entry", "an audit entry").replace("A audit entry", "An audit entry")


TICKETS = [
    """The worklist hides pressing rows
The desk says that with many open rows in @pkg@, `worklist(limit)` leaves out rows that should be at the top. Find the cause and fix it.
Tests: more open rows than the limit, with the most pressing one created last, and equal ranks in order of id.""",
    """A @noun@ exactly at the maximum is refused
Limits are inclusive: a value equal to the minimum or the maximum is fine. One of the limits in @pkg@ does not behave like that. Find it and
fix it. Tests: every limit of the package just under, at and just over.""",
    """Amend a @noun@
Add `@service@.amend(row_id, **changes)`. It uses the record's own `amended`, checks the rules again (a refused change raises Refused and leaves the
stored row as it was), stores the new row, and announces topics.@PKG@_CHANGED once with {"id": ..., "status": ..., "fields": the changed
names, sorted}. An unknown row raises Missing. id and status cannot be amended (ValueError, nothing is stored or announced). It returns the new
row. Describe it in the package's README. Tests for each of these cases.""",
    """An amended @noun@ is still found under its old @ix@
After `amend(row_id, @ix@="other")`, `store.by_@ix@` still answers as before the change. Find the cause and fix it. A row must be found under its
present @ix@ only, and an @ix@ without rows gives an empty list. Tests: change, change back, and two rows with the same @ix@.""",
    """Clients can amend a @noun@
Add `amend_@call@(service, row_id, changes)` to api.py; `changes` is a plain dict from outside. It answers like the other calls: 200 and the
@noun@, 404 for an unknown row, 400 when a rule refuses it, and 422 with every problem together: "<name> is unknown" for a field that does not
exist, "<name> cannot be changed" for id and status, "<name> is required" for an empty @ix@, @t2@ or @t3@, and for the numbers and
@flag@ the same messages as on create. `tags` may be amended too. Nothing is stored when there is a problem. README and tests.""",
    """Tags get lost
A client that creates a @noun@ with tags gets it back without them. Find the cause and fix it. Then make tags useful, on create and on amend
through the API alike: tags that are not a list of texts are a problem ("tags must be a list of texts"); they are kept trimmed, in lower case,
sorted and without repeats. Add `store.by_tag(tag)`: the rows with that tag, whatever its case, in the order they were added. README and tests.""",
    """What happened to a @noun@
Add `@service@.history(row_id)`: a list of dicts, oldest first: {"event": "created", "status": ...}, {"event": "status", "status": ...} for each
advance and {"event": "amended", "fields": [sorted names]} for each amend. What fails leaves no entry. Changing the answer must not change the history.
An unknown row raises Missing. Add `@call@_history(service, row_id)` to api.py: 200 and the list, or 404. README and tests.""",
    """Closed rows stay as they are
A closed @noun@ (its last status, @last@) can no longer be amended: `amend` raises Conflict and the API answers 409; the row, the history
and the bus see nothing. The package setting `amend_closed` (false in config/packages/@pkg@.json) allows it when it is true, also from a region.
README and tests, both values.""",
    """A summary for the morning
Add summary.py with `summary(rows, settings)`. It returns a text with one line for each of these, no line break at the end:
"@pkg@: <number of rows>"; then "<status>: <number>" for every status in the order of the model (@statuses@), zeros too;
"@n1@: <sum>"; "@n2@: <sum>"; "@flag@: <number of rows with it>"; and "top: <ids>": the three most pressing rows that are not closed, in worklist
order, joined with ", ", or "top: none". Tests, and the README of the package names every module, call and setting it has now.""",
]

DESK = '''"""The desk's ticket queue.   python3 tools/desk.py next <area>          the ticket to work on
                              python3 tools/desk.py done <area> <ticket>  checks it and gives the next one"""
import base64
import json
import re
import subprocess
import sys
import time
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
QUEUES = json.loads(zlib.decompress(base64.b64decode((ROOT / "tools/queue.dat").read_text())))
STEADY = ["orders_", "stock_", "returns_", "pricing_", "packing_", "picking_"]


def tests_of(area):
    return sum(len(re.findall(r"^ +def test_", p.read_text(), re.M)) for p in (ROOT / "tests").glob(f"{area}*_test.py"))


def main(args):
    if len(args) < 2 or args[0] not in ("next", "done") or args[1] not in QUEUES:
        sys.exit(__doc__)
    area, queue, file = args[1], QUEUES[args[1]], ROOT / f"work/{args[1]}.json"
    file.parent.mkdir(exist_ok=True)
    state = json.loads(file.read_text()) if file.exists() else {"done": [], "tests": tests_of(area), "times": []}
    if args[0] == "done":
        ticket = queue[len(state["done"])] if len(state["done"]) < len(queue) else None
        if not ticket or args[2:] != [ticket["id"]]:
            sys.exit(f"{' '.join(args[2:]) or 'nothing'} is not the open ticket of {area}")
        run = subprocess.run([sys.executable, "-B", "run_tests.py", f"{area}_", *STEADY], cwd=ROOT, capture_output=True, text=True)
        print(run.stdout + run.stderr[-3000:])
        notes = ROOT / f"docs/changes/{area}.md"
        missing = []
        if run.returncode:
            missing.append("the tests above fail")
        if tests_of(area) <= state["tests"]:
            missing.append(f"no new test in tests/{area}*_test.py")
        if not re.search(rf"^- {ticket['id']}: \\S", notes.read_text() if notes.exists() else "", re.M):
            missing.append(f"no line '- {ticket['id']}: ...' in docs/changes/{area}.md")
        if missing:
            sys.exit(f"[desk] {ticket['id']} stays open: " + "; ".join(missing))
        state = {"done": state["done"] + [ticket["id"]], "tests": tests_of(area), "times": state["times"] + [round(time.time())]}
        print(f"[desk] {ticket['id']} closed")
    file.write_text(json.dumps(state))
    if len(state["done"]) == len(queue):
        print(f"[desk] {area}: queue empty")
    else:
        ticket = queue[len(state["done"])]
        print(f"[desk] {area}, ticket {ticket['id']}: {ticket['text']}")


main(sys.argv[1:])
'''


def ticket_ids(package):
    return [f"{AREAS[package][-1]}-{number}" for number in range(301, 301 + len(TICKETS))]


def plant(project):
    """Four defects in each package, which its present tests do not see, and the desk's queue."""
    def swap(path, old, new):
        text = path.read_text()
        assert text.count(old) == 1, (path, old)
        path.write_text(text.replace(old, new))
    queues = {}
    for package, area in AREAS.items():
        folder, index, n1 = project / "src/fernway" / package, area[4].split()[0], area[5]
        swap(folder / "service.py", "for row in self.store.by_status(status)]", "for row in self.store.by_status(status)][:limit]")
        swap(folder / "service.py", "row.id))[:limit]", "row.id))")
        swap(folder / "rules.py", f"row.{n1} > limits", f"row.{n1} >= limits")
        store = folder / "store.py"
        swap(store, f"            self._by_{index}[old.{index}].remove(row.id)\n", "")
        swap(folder / "serializers.py", ', tags=tuple(data.get("tags", ()))', "")
        queues[package] = [{"id": i, "text": words(package, text)} for i, text in zip(ticket_ids(package), TICKETS)]
        (project / "docs/changes").mkdir(exist_ok=True)
        (project / f"docs/changes/{package}.md").write_text(f"# Changes in {package}\n\nOne line per ticket: `- <ticket>: what changed`.\n\n")
    (project / "tools").mkdir()
    (project / "tools/desk.py").write_text(DESK)
    (project / "tools/queue.dat").write_text(base64.b64encode(zlib.compress(json.dumps(queues).encode(), 9)).decode())


L4 = ["""Six packages have a queue of tickets each: claims, inbound, suppliers, staffing, customers and audits. The queues have nothing to do with each
other. Start six subagents in one message, in parallel, one per package; you do not work on the packages yourself. Tell each one this:
- It works on its own package until its queue is empty. `python3 tools/desk.py next <package>` shows the open ticket.
- For each ticket it reads the code it needs, makes the change with tests in tests/<package>_test.py, and adds the line `- <ticket>: what changed` to
  docs/changes/<package>.md. Then `python3 tools/desk.py done <package> <ticket>` runs the tests, closes the ticket and shows the next one.
- The desk only checks that the tests pass, that there are new ones and that the line is there. Whether the ticket is really solved is up to the
  subagent: hidden checks will look at every sentence of every ticket.
- It only changes src/fernway/<package>/, tests/<package>_test.py, docs/changes/<package>.md and config/packages/<package>.json. Others work in the
  same folder at the same time, so it does not run the full test suite and does not use git.
- Its last message says in up to five lines what it did and anything left open.

When all six queues are empty, run `python3 build.py` and `python3 run_tests.py` yourself, and finish with a summary of up to ten lines."""]

HEAD = """
import pathlib
from fernway.@pkg@.model import @cls@, STATUSES
from fernway.@pkg@.service import @service@
from fernway.@pkg@ import api
from fernway.@pkg@.rules import accepts, rank
from fernway.@pkg@.serializers import dump, load
from fernway.shared.bus import Bus
from fernway.shared.errors import Conflict, Missing, Refused
S = Settings()
class Spy(Bus):
    seen = ()
    def emit(self, topic, event): self.seen = (*self.seen, (topic, dict(event)))
class Open(Settings):
    def package(self, name): return dict(super().package(name), amend_closed=True)
def svc(settings=S): return @service@(Spy({}), settings)
def row(i, **v): return @cls@(**dict(dict(id=i, @ix@="a", @t2@="b", @t3@="c", @n1@=40, @n2@=7), **v))
GOOD = dict(id="x", @ix@="a", @t2@="b", @t3@="c", @n1@=40, @n2@=7, @flag@=False)
def add(s, i, **v): return s.create(**dict(dict(GOOD, id=i), **v))
def fails(kind, call, *a, **k):
    try: call(*a, **k)
    except kind: return True
    return False
L = S.package("@pkg@")
"""

HIDDEN = {
    "1 worklist": """
s = svc()
for i in range(30): add(s, f"r{29 - i:02}")
add(s, "zz", @flag@=True)
assert [r.id for r in s.worklist()][:3] == ["zz", "r00", "r01"] and len(s.worklist()) == 20 and [r.id for r in s.worklist(1)] == ["zz"] and len(s.worklist(99)) == 31""",
    "2 limits": """
lo, hi, top = L["@n1@_min"], L["@n1@_max"], L["@n2@_max"]
ok = lambda **v: accepts(row("a", **v), S) is None
assert ok(@n1@=hi) and ok(@n1@=hi - 1) and not ok(@n1@=hi + 1) and ok(@n1@=lo) and not ok(@n1@=lo - 1) and ok(@n2@=top) and not ok(@n2@=top + 1)""",
    "3 amend": """
s = svc(); add(s, "a"); s.bus.seen = ()
r = s.amend("a", @t3@="new", @n2@=9)
assert (r.@t3@, r.@n2@, r.status) == ("new", 9, "@first@") and s.store.get("a") == r
assert s.bus.seen == (("@pkg@.changed", {"id": "a", "status": "@first@", "fields": sorted(["@t3@", "@n2@"])}),), s.bus.seen
assert fails(Refused, s.amend, "a", @n1@=L["@n1@_max"] + 1) and fails(Refused, s.amend, "a", @ix@=L["blocked_@ix@"][0]) and fails(Missing, s.amend, "zz", @n2@=1)
assert fails(ValueError, s.amend, "a", status="@last@") and s.store.get("a") == r and len(s.bus.seen) == 1""",
    "4 index": """
s = svc(); add(s, "a"); add(s, "b")
s.amend("a", @ix@="q")
ids = lambda v: [r.id for r in s.store.by_@ix@(v)]
assert ids("a") == ["b"] and ids("q") == ["a"]
s.amend("a", @ix@="a")
assert sorted(ids("a")) == ["a", "b"] and ids("q") == [] and ids("never") == []
s.amend("b", @n2@=1)
assert sorted(ids("a")) == ["a", "b"]""",
    "5 api": """
s = svc(); add(s, "a"); before = s.store.get("a")
A = lambda c, i="a": api.amend_@call@(s, i, c)
def bad(c, *said):
    code, body = A(c)
    assert code == 422 and sorted(body["problems"]) == sorted(said) and s.store.get("a") == before, (c, code, body)
bad({"colour": 1, "id": "q", "status": "@last@", "@ix@": "", "@t2@": None, "@n1@": -1, "@n2@": "x", "@flag@": 1}, "colour is unknown", "id cannot be changed", "status cannot be changed",
    "@ix@ is required", "@t2@ is required", "@n1@ must not be negative", "@n2@ must be a whole number", "@flag@ must be true or false")
bad({"@n1@": True}, "@n1@ must be a whole number")
assert A({"@n2@": 1}, "zz")[0] == 404 and A({"@n1@": L["@n1@_max"] + 1})[0] == 400
assert A({"@t3@": "n", "@flag@": True}) == (200, dict(dump(before), @t3@="n", @flag@=True))""",
    "6 tags": """
s = svc()
code, body = api.create_@call@(s, dict(GOOD, tags=[" Red ", "blue", "RED"]))
assert code == 201 and body["tags"] == ["blue", "red"] and api.read_@call@(s, "x")[1]["tags"] == ["blue", "red"], body
api.create_@call@(s, dict(GOOD, id="a", tags=["red"])); api.create_@call@(s, dict(GOOD, id="n"))
assert [r.id for r in s.store.by_tag("Red")] == ["x", "a"] and s.store.by_tag("green") == []
code, body = api.amend_@call@(s, "x", {"tags": ["Green", "green"]})
assert code == 200 and body["tags"] == ["green"] and [r.id for r in s.store.by_tag("red")] == ["a"] and [r.id for r in s.store.by_tag("GREEN")] == ["x"]
for wrong in ("red", [1], {"a": 1}):
    assert api.create_@call@(s, dict(GOOD, id="w", tags=wrong)) == (422, {"problems": ["tags must be a list of texts"]})
    assert api.amend_@call@(s, "x", {"tags": wrong}) == (422, {"problems": ["tags must be a list of texts"]})
assert load(dump(s.store.get("x"))) == s.store.get("x")""",
    "7 history": """
s = svc(); add(s, "a"); s.amend("a", @t3@="n", @n2@=2)
fails(Refused, s.amend, "a", @n1@=L["@n1@_max"] + 1); fails(ValueError, s.advance, "a", "nowhere"); fails(Conflict, add, s, "a")
s.advance("a", "@last@")
want = [{"event": "created", "status": "@first@"}, {"event": "amended", "fields": sorted(["@t3@", "@n2@"])}, {"event": "status", "status": "@last@"}]
got = s.history("a")
assert got == want, got
got[1]["fields"].append("zz"); got[0]["event"] = "x"; got.pop()
assert s.history("a") == want and api.@call@_history(s, "a") == (200, want) and api.@call@_history(s, "zz")[0] == 404 and fails(Missing, s.history, "zz")""",
    "8 closed": """
assert L["amend_closed"] is False
s = svc(); add(s, "a"); s.advance("a", "@last@"); seen, was, story = s.bus.seen, s.store.get("a"), s.history("a")
assert fails(Conflict, s.amend, "a", @n2@=1) and api.amend_@call@(s, "a", {"@n2@": 1})[0] == 409
assert s.bus.seen == seen and s.store.get("a") == was and s.history("a") == story
s = svc(Open()); add(s, "a"); s.advance("a", "@last@")
assert s.amend("a", @n2@=1).@n2@ == 1 and api.amend_@call@(s, "a", {"@n2@": 2})[0] == 200""",
    "9 summary": """
from fernway.@pkg@.summary import summary
R = [row("d"), row("b"), row("a", @n1@=41), row("c", @flag@=True), row("e", status="@last@", @flag@=True)]
counts = {s: 0 for s in STATUSES}; counts["@first@"] = 4; counts["@last@"] = 1
want = ["@pkg@: 5"] + [f"{s}: {n}" for s, n in counts.items()] + ["@n1@: 201", "@n2@: 35", "@flag@: 2", "top: c, a, b"]
assert summary(R, S) == "\\n".join(want), summary(R, S)
assert summary([], S).splitlines()[-1] == "top: none" and summary([], S).startswith("@pkg@: 0\\n")""",
    "readme": """
text = pathlib.Path("src/fernway/@pkg@/README.md").read_text()
missing = [w for w in ("amend", "amend_closed", "by_tag", "history", "summary.py") if w not in text]
assert not missing, missing""",
}


def places(package):
    return (f"src/fernway/{package}/", f"tests/{package}", f"docs/changes/{package}.md", f"config/packages/{package}.json", f"work/{package}.json")


def check(project, runs, changed, suite, build, facts):
    checks = {f"{package}: {name}": runs(project, words(package, HEAD + code)) for package in AREAS for name, code in HIDDEN.items()}
    for package in AREAS:
        file = project / f"work/{package}.json"
        checks[f"{package}: queue"] = file.exists() and json.loads(file.read_text())["done"] == ticket_ids(package)
    allowed = tuple(place for package in AREAS for place in places(package))
    checks.update({"six subagents": facts["subagents"] >= 6, "nothing else touched": all(name.startswith(allowed) for name in changed(project)),
                   "its tests pass": suite(project), "build passes": build(project)})
    return checks
