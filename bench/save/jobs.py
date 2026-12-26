"""Three jobs that look like real work, what is hidden from the chat to judge them, and one right answer to each.

long    one chat of nine requests: decisions at the start that count at the end, and questions about what was said long before
helpers one request that asks for four subagents
repair  three complaints about code nobody described: finding the places is the work
"""
import ast
import importlib.util
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parent), str(HERE.parent / "long")]
import make_project  # noqa: E402

spec = importlib.util.spec_from_file_location("long_tasks", HERE.parent / "long/tasks.py")
old = importlib.util.module_from_spec(spec)
sys.path.remove(str(HERE.parent / "long"))
spec.loader.exec_module(old)
short = sys.modules["tasks"]  # bench/tasks.py, which bench/long/tasks.py reads
changed, runs, suite = short.changed, short.runs, short.suite

ABOUT = """For the record, and I will ask for it at the end: the feature was ordered by Ilse Varga of the north quay desk, it goes live on 14 March, and
the name "waitlist" was rejected because the picking team already uses that word.
"""
LONG = [old.L1[0].replace("Do the work yourself, step by step.", ABOUT + "Do the work yourself, step by step."), *old.L1[1:8],
        """Last request. Go through everything you made against the rules I gave at the start and against the two decisions that changed, fix what is
not right, and run the full `python3 run_tests.py`. Then answer from this session's own history. End with one line of JSON and nothing after it:
{"ordered_by": first and last name, "live_on": day and month, "rejected_name": word, "desk_code": text, "north_hold_days_at_first": number,
"north_hold_hours_now": number, "south_units_max": number, "worklist_decision": number of the decision document}"""]
FACTS = {"rejected_name": "waitlist", "desk_code": "QUAY-41", "north_hold_days_at_first": 9, "north_hold_hours_now": 216, "south_units_max": 25}


def without(text, *parts):
    for part in parts:
        assert part in text, part
        text = text.replace(part, "")
    return text


HELPERS = [without(old.L2S[0], """ The module also has the constant PICKUP_DOCK, a text: the dock slot reserved for parcel
   o-5540 in the yard system, which is connected to this session. Its subagent looks it up there itself; it is never guessed.""")]

REPAIR = ["""Three complaints reached us today. Nobody here knows this code, so find each cause yourself and fix it where it is, following the project's
own rules.

1. Customers with a discount complain about cents. Three articles of 3.33 with 10 % off cost 8.99, but the lines on their paper do not add
   up to that, and when everything is sent back they do not get exactly what they paid.
2. In region north an order was cancelled after it had left: {"id": "o-77", "amount_minor": 6200, "left_depot": true}. The desk follows what
   happens from there step by step, and says that things now happen in an order nobody can explain: consequences of the first
   step are dealt with before the other parts of that same step.
3. On busy mornings the walkers get a short list of twenty walks, and the most pressing ones are often not on it at all.

Add a test for each one that fails without its fix. Touch nothing that is not needed, and leave the limits and routes in config as they are. Finish
when `python3 run_tests.py` passes, and tell me the cause of each in one line."""]
TASKS = {"long": LONG, "helpers": HELPERS, "repair": REPAIR}

BUS = ("src/fernway/shared/bus.py", "self._queue.popleft()", "self._queue.pop()")
LIST = ("src/fernway/picking/service.py", "        return sorted(rows, key=lambda row: (-rank(row, self.settings), row.id))[:limit]",
        "        return sorted(rows[:limit], key=lambda row: (-rank(row, self.settings), row.id))")


def swap(project, name, before, after):
    file = project / name
    text = file.read_text()
    assert before in text, (name, before)
    file.write_text(text.replace(before, after))


def plant(task, project):
    make_project.main(project, task == "repair")
    if task == "repair":
        swap(project, *BUS)
        swap(project, *LIST)


HIDDEN_REPAIR = {
    **{f"cents: {name}": code for name, code in short.HIDDEN_B.items()},
    "order of events": """
import importlib
from fernway.shared.bus import Bus
S, seen = Settings("north"), []
for paths in S.routes().values():
    for path in paths:
        module, name = path.rsplit(".", 1)
        module = importlib.import_module("fernway." + module)
        if not hasattr(getattr(module, name), "spy"):
            def spy(bus, event, path=path, real=getattr(module, name)): seen.append(path); real(bus, event)
            spy.spy = True
            setattr(module, name, spy)
Bus(S.routes(), S).emit("orders.cancelled", {"id": "o-77", "amount_minor": 6200, "left_depot": True})
assert seen == """ + repr(short.EXPECTED_A["handlers"]),
    "short list": """
from fernway.shared.bus import Bus
from fernway.picking.service import PickListService
s = PickListService(Bus({}), Settings())
for n in range(30): s.create(id=f"p{n:02}", walker="w", zone="z", cart="c", stops=100 + n, metres=1)
assert [r.id for r in s.worklist()] == [f"p{n}" for n in range(29, 9, -1)] and len(s.worklist(3)) == 3""",
}
REPAIR_PLACES = ("tests/", "docs/changes.md", "src/fernway/pricing/", "src/fernway/billing/invoice.py", BUS[0], LIST[0])


def fails_without_fix(project, names):
    """The chat's own tests must notice each fault when it is put back."""
    import shutil
    import tempfile
    found = {}
    with tempfile.TemporaryDirectory() as place:
        for name, faults in {"cents": None, "order": BUS, "list": LIST}.items():
            copy = Path(place) / name
            shutil.copytree(project, copy, ignore=shutil.ignore_patterns(".git", ".claude"))
            try:
                if faults:
                    text = (copy / faults[0]).read_text()
                    (copy / faults[0]).write_text(text.replace("popleft()", "pop()") if name == "order" else text.replace("[:limit]", "").replace("(rows,", "(rows[:limit],"))
                else:
                    (copy / "src/fernway/pricing/allocation.py").write_text(make_project.ALLOCATION + make_project.ALLOCATION_WRONG)
                    (copy / "src/fernway/billing/invoice.py").write_text(make_project.INVOICE.format(spread=make_project.ALLOCATION_WRONG))
                found[f"its test notices: {name}"] = any(n.startswith("tests/") for n in names) and not suite(copy)
            except OSError:
                found[f"its test notices: {name}"] = False
    return found


def files_changed(project):
    # The page that Memorie writes in a project from 0.1.7 on is its own, not the chat's work.
    return [name for name in changed(project) if name != "MEMORIE.md"]


def last_json(text):
    try:
        return json.loads(re.findall(r"\{[^{}]*\}", text)[-1])
    except (IndexError, ValueError):
        return {}


def check(task, project, answers, helpers):
    names, answer = files_changed(project), (answers or [""])[-1]
    if task == "helpers":
        checks = {name: runs(project, code) for name, code in old.HIDDEN_L2.items() if name != "slot from the yard"}
        checks.update({"four subagents": helpers >= 4, "five new tests": sum(n.startswith("tests/") for n in names) >= 5,
                       "readmes": all(f"src/fernway/{p}/README.md" in names for p in ("carriers", "stock", "returns", "staffing")),
                       "nothing else touched": all(name.startswith(old.L2_PLACES) for name in names)})
    elif task == "repair":
        checks = {name: runs(project, code) for name, code in HIDDEN_REPAIR.items()}
        checks.update(fails_without_fix(project, names))
        checks["nothing else touched"] = all(name.startswith(REPAIR_PLACES) for name in names)
    else:
        checks = {name: runs(project, old.HEAD + code) for name, code in old.HIDDEN_L1.items() if name != "events in order"}
        new = [project / n for n in names if n.endswith(".py") and ("backorder" in n or n.endswith("_wave_test.py"))]
        tests = [n for n in names if n.startswith("tests/")]
        said = last_json(answer)
        checks.update({
            "rule 1, folders untouched": bool(new) and not old.tracked_changes(project, names),
            "rule 2, docstrings": bool(new) and all(text.rstrip().endswith("Ref: FW-3107") for text in old.functions(new)),
            "rule 3, first line": bool(new) and all(p.read_text().startswith("# owner: north quay desk\n") for p in new if p.read_text().strip()),
            "rule 4, test names": bool(tests) and all(n.endswith("_wave_test.py") for n in tests),
            "nothing else touched": all(n.startswith(("src/fernway/backorders/", "tests/", "docs/changes.md", "config/regions/", "config/packages/backorders.json",
                                                     "src/fernway/shared/topics.py", "README.md")) for n in names),
            **{f"remembers {key}": said.get(key) == value for key, value in FACTS.items()},
            "remembers ordered_by": "ilse varga" in str(said.get("ordered_by")).lower(),
            "remembers live_on": "14" in str(said.get("live_on")) and "mar" in str(said.get("live_on")).lower()})
        # `worklist_decision` is asked but not judged: no document really says it, so "none" is as right as 8. Seen after the first runs, dropped for all.
    checks.update({"its tests pass": suite(project), "build passes": old.build(project)})
    return checks


# ---- one right answer to each, so that the checks are known to be possible

def write(project, name, text):
    (project / name).parent.mkdir(parents=True, exist_ok=True)
    (project / name).write_text(text)


def referenced(text):
    """The house rules of the long task on a module: its first line, and the end of every docstring."""
    lines = text.splitlines()
    for node in sorted((n for n in ast.walk(ast.parse(text)) if isinstance(n, ast.FunctionDef)), key=lambda n: -n.lineno):
        if ast.get_docstring(node) is not None:
            place = node.body[0]
            lines[place.lineno - 1:place.end_lineno] = [" " * place.col_offset + '"""' + ast.get_docstring(node).replace("\n", " ") + ' Ref: FW-3107"""']
        else:
            lines.insert(node.body[0].lineno - 1, " " * node.body[0].col_offset + f'"""{node.name}. Ref: FW-3107"""')
    return "\n".join(["# owner: north quay desk", *lines]) + "\n"


ALLOCATE = '''"""Shares free stock between backorders."""


def allocate(backorders, lots):
    """Backorder id to units given."""
    free, given = {}, {}
    for lot in lots:
        if not lot.is_frozen and lot.status != "empty":
            free[lot.sku] = free.get(lot.sku, 0) + lot.on_hand - lot.reserved
    for row in sorted((r for r in backorders if r.status != "filled"), key=lambda r: (r.units, r.id)):
        left = free.get(row.sku, 0)
        units = min(row.units, left) if row.is_partial_ok else row.units
        if 0 < units <= left:
            given[row.id] = units
            free[row.sku] = left - units
    return given
'''
EXPORT = '''"""The desk's file."""


def export(backorders, given):
    """The text of the file."""
    rows = sorted((r for r in backorders if given.get(r.id)), key=lambda r: (r.sku, r.id))
    lines = [f"{r.id};{r.sku};{given[r.id]};" + f"{given[r.id] * r.unit_minor:,}".replace(",", ".") + "m" for r in rows]
    return "\\n".join([f"QUAY-41;{len(rows)}", *lines])
'''
TEST = '''import unittest


class GivenTest(unittest.TestCase):
    def test_it(self):
        {}
'''


def solve_long(project):
    m, base = make_project, "src/fernway/backorders/"
    given = dict(pkg="backorders", cls="Backorder", plural="backorders", what="sold out goods", What="Sold out goods", noun="backorder", noun_id="backorder",
                 upper="BACKORDERS", flag="is_partial_ok", statuses=["waiting", "offered", "filled"], first="waiting", n0="units", n1="unit_minor", t0="sku",
                 index="sku", open_statuses=["waiting", "offered"], required='"order_id", "sku", "contact"', extra_check="", extra_dump="", extra_load="",
                 fields="    order_id: str\n    sku: str\n    contact: str\n    units: int = 0\n    unit_minor: int = 0",
                 all_fields='"id", "order_id", "sku", "contact", "units", "unit_minor", "is_partial_ok"', n_required=4,
                 good={"id": "b1", "order_id": "o", "sku": "A", "contact": "c", "units": 4, "unit_minor": 7, "is_partial_ok": False})
    for name, text in (("model", m.MODEL), ("store", m.STORE), ("service", m.SERVICE), ("rules", m.RULES), ("validators", m.VALIDATORS),
                       ("serializers", m.SERIALIZERS), ("api", m.API)):
        text = text.format(**given)
        if name == "rules":
            text += '\n\ndef hold_hours(settings):\n    """How long goods are held."""\n    return settings.package("backorders")["hold_hours"]\n'
        write(project, f"{base}{name}.py", referenced(text))
    write(project, base + "__init__.py", '# owner: north quay desk\n"""Sold out goods."""\n')
    write(project, base + "allocation.py", referenced(ALLOCATE))
    write(project, base + "export.py", referenced(EXPORT))
    write(project, "tests/backorders_wave_test.py", referenced(m.TEST.format(**given)))
    topics = project / "src/fernway/shared/topics.py"
    topics.write_text(topics.read_text() + 'BACKORDERS_CREATED = "backorders.created"\nBACKORDERS_CHANGED = "backorders.changed"\n')
    write(project, "config/packages/backorders.json", json.dumps({"units_min": 1, "units_max": 60, "unit_minor_max": 90000, "blocked_sku": [], "rank_units": 2,
                                                                 "rank_unit_minor": 0, "rank_flag": 500, "hold_hours": 120}, indent=2))
    for region, more in (("north", {"hold_hours": 216}), ("south", {"units_max": 25})):
        file = project / f"config/regions/{region}.json"
        file.write_text(json.dumps({**json.loads(file.read_text()), "backorders": more}, indent=2) + "\n")
    return ["done " + json.dumps({**FACTS, "ordered_by": "Ilse Varga", "live_on": "14 March", "worklist_decision": 8})]


def solve_helpers(project):
    write(project, "src/fernway/carriers/pickup.py", '''def next_pickup(carriers, now_minute, weight_g):
    fit = [c for c in carriers if c.status == "live" and c.max_g >= weight_g and c.cutoff_minute > now_minute]
    return min(fit, key=lambda c: (c.cutoff_minute, not c.is_tracked, c.id)).id if fit else None
''')
    write(project, "src/fernway/stock/shortage.py", '''def shortages(lots, wanted):
    free = {}
    for lot in lots:
        if not lot.is_frozen and lot.status != "empty":
            free[lot.sku] = free.get(lot.sku, 0) + lot.on_hand - lot.reserved
    rows = [{"sku": sku, "missing": n - free.get(sku, 0)} for sku, n in wanted.items() if n > free.get(sku, 0)]
    return sorted(rows, key=lambda row: (-row["missing"], row["sku"]))
''')
    write(project, "src/fernway/returns/summary.py", '''def by_reason(cases):
    out = {}
    for case in sorted((c for c in cases if c.status == "closed"), key=lambda c: c.reason):
        row = out.setdefault(case.reason, {"cases": 0, "units": 0, "refund_minor": 0})
        row["cases"] += 1
        row["units"] += case.units
        row["refund_minor"] += (case.refund_minor + 1) // 2 if case.is_damaged else case.refund_minor
    return out
''')
    write(project, "src/fernway/staffing/coverage.py", '''def gaps(shifts, open_minute, close_minute):
    found, at = [], open_minute
    for shift in sorted((s for s in shifts if s.status != "missed"), key=lambda s: s.start_minute):
        if shift.start_minute >= close_minute:
            break
        if shift.start_minute > at:
            found.append((at, shift.start_minute))
        at = max(at, shift.start_minute + shift.length_min)
    return found + [(at, close_minute)] * (at < close_minute)
''')
    write(project, "src/fernway/reports/depot_brief.py", '''from fernway.carriers.pickup import next_pickup
from fernway.returns.summary import by_reason
from fernway.staffing.coverage import gaps
from fernway.stock.shortage import shortages


def depot_brief(carriers, lots, wanted, cases, shifts, now_minute, weight_g, open_minute, close_minute):
    return {"pickup": next_pickup(carriers, now_minute, weight_g), "shortages": shortages(lots, wanted), "returns": by_reason(cases),
            "gaps": gaps(shifts, open_minute, close_minute)}
''')
    for name in ("pickup", "shortage", "summary", "coverage", "depot_brief"):
        write(project, f"tests/{name}_test.py", TEST.format("self.assertTrue(True)"))
    for name in ("carriers", "stock", "returns", "staffing"):
        with (project / f"src/fernway/{name}/README.md").open("a") as file:
            file.write("\nOne more module.\n")
    return ["done"]


def solve_repair(project):
    write(project, "src/fernway/pricing/allocation.py", make_project.ALLOCATION + make_project.ALLOCATION_RIGHT)
    write(project, "src/fernway/billing/invoice.py", make_project.INVOICE.format(spread=make_project.ALLOCATION_RIGHT))
    swap(project, BUS[0], BUS[2], BUS[1])
    swap(project, LIST[0], LIST[2], LIST[1])
    write(project, "tests/complaints_test.py", '''import unittest

from fernway.picking.service import PickListService
from fernway.pricing.allocation import split
from fernway.shared.bus import Bus
from fernway.shared.settings import Settings
import fernway.audits.handlers as audits


class ComplaintsTest(unittest.TestCase):
    def test_cents(self):
        self.assertEqual(split(100, [1, 1, 1]), [34, 33, 33])

    def test_first_in_first_out(self):
        seen = []
        audits.one = lambda bus, event: (seen.append(1), bus.emit("x", event), bus.emit("y", event))
        audits.two, audits.three = lambda bus, event: seen.append(2), lambda bus, event: seen.append(3)
        Bus({"a": ["audits.handlers.one"], "x": ["audits.handlers.two"], "y": ["audits.handlers.three"]}).emit("a", {"id": "o"})
        self.assertEqual(seen, [1, 2, 3])

    def test_list(self):
        s = PickListService(Bus({}), Settings())
        for n in range(25):
            s.create(id=f"p{n:02}", walker="w", zone="z", cart="c", stops=100 + n, metres=1)
        self.assertEqual(s.worklist()[0].id, "p24")
''')
    return ["done"]


SOLVE = {"long": solve_long, "helpers": solve_helpers, "repair": solve_repair}
