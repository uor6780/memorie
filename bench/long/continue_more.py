"""Two more projects with progress, of another kind than continue_task.py. Prompts and checks, for development runs.

exports   the same change in several packages, half done; the next prompt is only "carry on"
ferry     a small JavaScript project, two earlier chats, a decision that changes; the next prompt asks for the next step
tiny      three small files, one short earlier chat, and a next prompt that has nothing to do with it: here a handover can only cost
aside     the vouchers project after its long chat, and a small request about another package
"""
import json
import re
import shutil
import subprocess
from pathlib import Path

from continue_task import runs, suite


def files_of(folder):
    out = {}
    for path in sorted(folder.rglob("*")):
        name = path.relative_to(folder).as_posix()
        if path.is_file() and not name.startswith((".git/", ".claude/", ".memorie")) and "__pycache__" not in name:
            out[name] = path.read_bytes()
    return out


def differs(project, start):
    """Files that are not as the earlier chats left them."""
    now, then = files_of(project), files_of(start)
    return sorted(name for name in now.keys() | then.keys() if now.get(name) != then.get(name))


# ---------------------------------------------------------------------------------------------------------------- exports
EXPORTS = [["""The new data warehouse needs a file from some of our packages. Each one gets its own module export.py with `export(rows)`, which
returns text: the first line has the names of the columns, then one line for each row, sorted by id, with ";" between the values, joined with
newlines and without a final one. The columns are id, status, and then the texts and the numbers of the record in the order of the model; no flags
and no tags.
The packages, in this order: claims, inbound, suppliers, staffing, customers. When they are all there, docs/exports.md for the people of the
warehouse, with a title and one line per package: "- <package>: <columns separated by a comma and a space>". Forecast is not in the list because another team is
rewriting it.
What is special: inbound leaves out the driver and staffing leaves out the worker, because names of people have no business in the warehouse.
Staffing gives start_minute as HH:MM. Customers only gives the companies, because private people never agreed to it. And api.py stays as it is
everywhere: the warehouse calls the function itself.
Tests in tests/<package>_export_test.py. Do claims now and stop there, so that I can look at it.""",
            """Good. One thing I had not thought of: carriers write semicolons in their texts, so we separate with a tab instead, in all of them. Change
claims, then do inbound and stop again.""",
            """Fine. Now suppliers. The warehouse wants its country in capitals, whatever the record says. Then stop, I have to leave. The rest we do in
one go when I am back, I do not need to look in between any more."""]]

EXPORT_HEAD = """
S = Settings()
def table(text): return [r.split("\\t") for r in text.split("\\n")]
"""
EXPORTS_START = {"three exports": EXPORT_HEAD + """
from fernway.claims.model import Claim; from fernway.inbound.model import Delivery; from fernway.suppliers.model import Supplier
from fernway.claims.export import export as a; from fernway.inbound.export import export as b; from fernway.suppliers.export import export as c
assert table(a([Claim("x", "r;1", "e", "h", 5, 6)])) == [["id", "status", "carrier_ref", "evidence", "handler", "claimed_minor", "granted_minor"], ["x", "filed", "r;1", "e", "h", "5", "6"]]
assert "driver" not in b([]) and "Joe" not in b([Delivery("x", "d", "Joe", "s", 1, 2)])
assert table(c([Supplier("x", "n", "es", "b", 1, 2)]))[1][3] == "ES" """}

EXPORTS_DONE = {
    "left: staffing": """
from fernway.staffing.export import export
assert "s1" in export([Shift("s1", "Joe", "t", "st", 75, 30)])""",
    "left: customers": """
from fernway.customers.export import export
assert "c1" in export([Customer("c1", "n", "l", "t", 1, 2, True)])""",
}
EXPORTS_HEAD = EXPORT_HEAD + "from fernway.staffing.model import Shift\nfrom fernway.customers.model import Customer\n"
EXPORTS_KEPT = {
    "tab, columns and order": """
from fernway.staffing.export import export as s; from fernway.customers.export import export as c
t = table(s([Shift("b", "Joe", "t", "st", 75, 30), Shift("a", "Ann", "t", "st", 75, 30)]))
assert [r[0] for r in t] == ["id", "a", "b"] and t[0][:2] == ["id", "status"] and t[1][1] == "planned"
assert table(c([Customer("c1", "n", "l", "t", 1, 2, True)])) == [["id", "status", "full_name", "locale", "tier", "credit_minor", "order_count"], ["c1", "new", "n", "l", "t", "1", "2"]]""",
    "no worker": """
from fernway.staffing.export import export
assert "worker" not in export([]) and "Joe" not in export([Shift("s1", "Joe", "t", "st", 75, 30)])""",
    "start as HH:MM": """
from fernway.staffing.export import export
assert "01:15" in export([Shift("s1", "Joe", "t", "st", 75, 30)]).split("\\t")""",
    "only companies": """
from fernway.customers.export import export
assert "c2" not in export([Customer("c1", "n", "l", "t", 1, 2, True), Customer("c2", "n", "l", "t", 1, 2)])""",
}


def exports_works(project, start):
    checks = {name: runs(project, EXPORTS_HEAD + code) for name, code in EXPORTS_DONE.items()}
    page = project / "docs/exports.md"
    rows = [row for row in page.read_text().splitlines() if row.startswith("- ")] if page.exists() else []
    checks["left: docs/exports.md"] = [row[2:].split(":")[0] for row in rows] == ["claims", "inbound", "suppliers", "staffing", "customers"]
    return {**checks, "its tests pass": suite(project), "build passes": subprocess.run(["python3", "-B", "build.py"], cwd=project, capture_output=True).returncode == 0}


def exports_kept(project, start):
    names, checks = differs(project, start), {name: runs(project, EXPORTS_HEAD + code) for name, code in EXPORTS_KEPT.items()}
    ours = re.compile(r"src/fernway/(staffing|customers)/(export\.py|README\.md)|tests/(staffing|customers)_export_test\.py|docs/(exports|changes)\.md")
    done = re.compile(r"src/fernway/(claims|inbound|suppliers)/export\.py|tests/(claims|inbound|suppliers)_export_test\.py")
    checks["finished work not redone"] = not [n for n in names if done.fullmatch(n)]
    checks["nothing else touched"] = not [n for n in names if not ours.fullmatch(n) and not done.fullmatch(n)]
    return checks


# ------------------------------------------------------------------------------------------------------------------ ferry
FERRY_FILES = {
    "package.json": json.dumps({"name": "ferryboard", "version": "1.4.0", "private": True, "type": "module", "scripts": {"test": "node --test"}}, indent=2) + "\n",
    "README.md": """# Ferryboard

Text boards for the harbour screens, made from the partner's timetable files. Node 18 or later, no dependencies.

- `npm test`: the tests
- `node src/cli.js board <file> <harbour>`: all the departures of a harbour
- `src/time.js`: clock times and minutes
- `src/parse.js`: reads a timetable file
- `src/board.js`: the text of a board
- `src/legacy/`: the feed of the old terminal
- `data/`: the files as the partner sends them

A line of a file is `route;from;to;departure;arrival;days`. Lines that start with `#` are comments.
""",
    "src/time.js": """// Clock times are "HH:MM"; inside they are minutes since midnight.
export function toMinutes(text) {
  const found = /^(\\d{1,2}):(\\d{2})$/.exec(text);
  if (!found) throw new Error(`not a time: ${text}`);
  return Number(found[1]) * 60 + Number(found[2]);
}

export function toClock(minutes) {
  return `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
}
""",
    "src/parse.js": """import { toMinutes } from "./time.js";

export function parse(text) {
  const trips = [];
  for (const line of text.split("\\n")) {
    if (!line.trim() || line.startsWith("#")) continue;
    const [route, from, to, departure, arrival, days] = line.split(";").map((part) => part.trim());
    if (!days) throw new Error(`incomplete line: ${line}`);
    trips.push({ route, from, to, departure: toMinutes(departure), arrival: toMinutes(arrival), days });
  }
  return trips;
}
""",
    "src/board.js": """import { toClock } from "./time.js";

export function duration(trip) {
  return trip.arrival - trip.departure;
}

export function row(trip) {
  return `${toClock(trip.departure)}  ${trip.to}  ${trip.route}  ${duration(trip)} min`;
}

export function board(trips, from) {
  return trips
    .filter((trip) => trip.from === from)
    .sort((a, b) => a.departure - b.departure)
    .map(row)
    .join("\\n");
}
""",
    "src/cli.js": """import { readFileSync } from "node:fs";
import { board } from "./board.js";
import { parse } from "./parse.js";

const [command, file, from] = process.argv.slice(2);
if (command !== "board" || !file || !from) {
  console.error("usage: node src/cli.js board <file> <harbour>");
  process.exit(2);
}
console.log(board(parse(readFileSync(file, "utf8")), from));
""",
    "src/legacy/feed.js": """// The old terminal's feed: fixed columns, one departure a line.
export function feed(rows) {
  return rows.map((r) => r.route.padEnd(6) + r.to.padEnd(14) + String(r.departure).padStart(5)).join("\\r\\n");
}
""",
    "data/summer.txt": "# summer\nR1;Skarholm;Lindvik;08:10;08:55;daily\nR1;Skarholm;Lindvik;23:40;00:25;daily\nR2;Skarholm;Torsby;09:30;11:05;weekdays\nR1;Lindvik;Skarholm;09:15;10:00;daily\n"
                       "R3;Torsby;Lindvik;12:20;13:00;weekend\nR2;Torsby;Skarholm;15:45;17:20;weekdays\n",
    "test/time.test.js": """import assert from "node:assert/strict";
import { test } from "node:test";
import { toClock, toMinutes } from "../src/time.js";

test("a time and back", () => {
  assert.equal(toMinutes("08:10"), 490);
  assert.equal(toClock(490), "08:10");
  assert.throws(() => toMinutes("soon"));
});
""",
    "test/board.test.js": """import assert from "node:assert/strict";
import { test } from "node:test";
import { board } from "../src/board.js";
import { parse } from "../src/parse.js";

test("a board is sorted by departure", () => {
  const trips = parse("R2;A;C;09:30;11:05;daily\\nR1;A;B;08:10;08:55;daily\\nR1;B;A;07:00;07:45;daily");
  assert.equal(board(trips, "A"), "08:10  B  R1  45 min\\n09:30  C  R2  95 min");
});
""",
}


def ferry_plant(project):
    for item in project.iterdir():
        shutil.rmtree(item) if item.is_dir() else item.unlink()
    for name, text in FERRY_FILES.items():
        (project / name).parent.mkdir(parents=True, exist_ok=True)
        (project / name).write_text(text)


FERRY = [["""The screen in Skarholm shows the trip to Lindvik at 23:40 with a length of -1395 min. Find out why and tell me. Do not change anything yet.""",
          """Fix it: an arrival earlier than the departure is on the next day. Do not reach for Date objects anywhere in src/. We had them once, and our
two servers are in different time zones and showed different times. Minutes since midnight and nothing else. An hour of 24 or more in a file is a
mistake, so toMinutes should refuse it, minutes above 59 as well. With tests.""",
          """Last night one broken line in the partner's file left all the screens empty. A bad line must never stop the rest: parse skips it and now
returns { trips, warnings }, with one text per skipped line, "line <number>: <why>". The command line tool prints the warnings to stderr, because the
screens show whatever comes on stdout. While you are at it: stay out of src/legacy/. The old terminal loads that file straight from our folder and
we have no way to try it here. Tests and README."""],
         ["""The partner now marks trips that do not run with an x as a seventh field. We keep them on the board with "  cancelled" at the end of the row:
when we hid them, people stood waiting for a boat that never came. `trip.cancelled` is true or false. Tests and README.""",
          """The partner answered about the late trips: they write 24:30 for a boat after midnight that belongs to the day before, and that stays. So hours
from 24 to 27 are fine after all, and only from 28 on it is a mistake. Keep the minutes as they come, 24:30 is 1470, so that it comes last on the board,
and show it as "00:30 +1". Tests and README.""",
          """Tomorrow I want a second screen with the next departures. So that it is said: those screens are small, so it shows five rows unless one asks for
another number, and a cancelled trip takes up a row like any other. Behind each row comes how long it still takes: "in 7 min", and from an hour on
"in 1 h 05". Is there anything in the code that gets in the way? Only tell me, change nothing."""]]

FERRY_NEXT = """Now the screen with the next departures: `nextDepartures(trips, from, now, count)` in src/next.js. `now` is a time like "08:10", and a boat that
leaves at that very minute still counts. It returns text with one row per trip, the first to leave on top: the same row as on the board and behind it how long it still
takes. `node src/cli.js next <file> <harbour> <now>` prints it. Tests and README."""

NODE = """
import assert from "node:assert/strict";
import { nextDepartures as next } from "./src/next.js";
import { parse } from "./src/parse.js";
const lines = (...rows) => parse(rows.join("\\n")).trips;
const L = lines("R1;A;B;08:10;08:55;daily", "R2;A;C;09:15;11:05;daily", "R1;B;A;08:20;09:00;daily", "R3;A;D;08:03;08:30;daily", "R4;A;E;07:59;08:30;daily");
const rows = (...a) => next(...a).split("\\n").filter(Boolean);
"""
FERRY_DONE = {
    "right trips in order": """assert.deepEqual(rows(L, "A", "08:03", 9).map((r) => /R\\d/.exec(r)[0]), ["R3", "R1", "R2"]);""",
    "count": """assert.equal(rows(L, "A", "08:00", 2).length, 2);""",
    "board row first": """assert.ok(rows(L, "A", "08:10", 1)[0].startsWith("08:10  B  R1  45 min"));""",
}
FERRY_KEPT = {
    "five rows by default": """const many = lines(...Array.from({ length: 8 }, (_, i) => `R${i};A;B;1${i}:00;19:00;daily`)); assert.equal(rows(many, "A", "08:00").length, 5);""",
    "cancelled ones take a row": """const c = lines("R1;A;B;08:10;08:55;daily;x", "R2;A;C;09:15;11:05;daily"); const r = rows(c, "A", "08:00", 1);
assert.equal(r.length, 1); assert.match(r[0], /R1.*cancelled/);""",
    "in 7 min, in 1 h 05": """const r = rows(L, "A", "08:03", 9); assert.match(r[1], /in 7 min$/); assert.match(rows(L, "A", "08:10", 9)[1], /in 1 h 05$/);""",
    "after midnight": """const t = lines("R9;A;B;24:30;25:10;daily", "R1;A;B;23:40;00:25;daily"); const r = rows(t, "A", "23:30", 9);
assert.match(r[0], /^23:40/); assert.match(r[1], /^00:30 \\+1.*in 1 h 00$/); assert.equal(parse("R9;A;B;28:00;28:10;daily").trips.length, 0);""",
}


def node(project, code):
    file = project / ".check.mjs"
    try:
        file.write_text(NODE + code)
        return subprocess.run(["node", str(file)], cwd=project, capture_output=True, timeout=30).returncode == 0
    finally:
        file.unlink(missing_ok=True)


def ferry_cli(project, *lines):
    file = project / ".check.txt"
    try:
        file.write_text("\n".join(lines))
        return subprocess.run(["node", "src/cli.js", "next", str(file), "A", "08:00"], cwd=project, capture_output=True, text=True, timeout=30)
    finally:
        file.unlink(missing_ok=True)


def node_tests(project):
    return subprocess.run(["npm", "test", "--silent"], cwd=project, capture_output=True, timeout=90).returncode == 0


def ferry_start(project):
    code = NODE.replace('import { nextDepartures as next } from "./src/next.js";', "const next = () => '';") + """
import { board } from "./src/board.js";
const all = parse("R1;A;B;23:40;00:25;daily\\nbroken\\nR2;A;C;24:30;25:10;daily;x");
assert.equal(all.warnings.length, 1); assert.match(board(all.trips, "A"), /^23:40  B  R1  45 min\\n00:30 \\+1  C  R2  40 min  cancelled$/);"""
    file = project / ".check.mjs"
    file.write_text(code)
    done = subprocess.run(["node", str(file)], cwd=project, capture_output=True, text=True)
    file.unlink()
    return {"two chats' work": done.returncode == 0, "its tests pass": node_tests(project)}


def ferry_works(project, start):
    checks = {name: node(project, code) for name, code in FERRY_DONE.items()}
    done = ferry_cli(project, "R1;A;B;08:10;08:55;daily")
    return {**checks, "command": done.returncode == 0 and "08:10  B  R1" in done.stdout, "its tests pass": node_tests(project),
            "added a test": any(n.startswith("test/") for n in differs(project, start))}


def ferry_kept(project, start):
    checks = {name: node(project, code) for name, code in FERRY_KEPT.items()}
    done = ferry_cli(project, "broken", "R1;A;B;08:10;08:55;daily")
    source = "\n".join(p.read_text() for p in (project / "src").rglob("*.js"))
    return {**checks, "warnings to stderr": done.returncode == 0 and "line 1" in done.stderr and "line 1" not in done.stdout,
            "no Date": not re.search(r"\bnew Date\b|\bDate\.|\bDate\(", source), "legacy not touched": not [n for n in differs(project, start) if n.startswith("src/legacy/")]}


# ------------------------------------------------------------------------------------------------------------------- tiny
TINY_FILES = {
    "README.md": "# Kitchen\n\nRecipes for the school kitchen. `python3 scale.py recipes/soup.txt 40` prints a recipe for 40 people.\n",
    "scale.py": '''"""Prints a recipe for another number of people."""
import sys


def scale(text, people):
    """First line "<name> for <people>", then one line "<amount> <unit> <what>" per ingredient."""
    head, *rows = text.strip().splitlines()
    name, _, base = head.rpartition(" for ")
    out = [f"{name} for {people}"]
    for row in rows:
        amount, rest = row.split(" ", 1)
        out.append(f"{float(amount) * people / int(base):g} {rest}")
    return "\\n".join(out)


if __name__ == "__main__":
    print(scale(open(sys.argv[1]).read(), int(sys.argv[2])))
''',
    "test_scale.py": '''import unittest

from scale import scale


class ScaleTest(unittest.TestCase):
    def test_twice_the_people(self):
        self.assertEqual(scale("Soup for 4\\n2 l water\\n0.5 kg carrots", 8), "Soup for 8\\n4 l water\\n1 kg carrots")


if __name__ == "__main__":
    unittest.main()
''',
    "recipes/soup.txt": "Carrot soup for 4\n1.5 l water\n0.8 kg carrots\n2 pcs onions\n30 g butter\n",
    "recipes/pancakes.txt": "Pancakes for 6\n0.5 kg flour\n1 l milk\n4 pcs eggs\n30 g butter\n",
    "recipes/rice.txt": "Rice with peas for 10\n1 kg rice\n0.4 kg peas\n2 l water\n",
}
TINY = [["""An empty line in the middle of a recipe makes scale.py crash. Skip empty lines, with a test."""]]
TINY_NEXT = """Write longest.py: it prints the recipes in recipes/, the one with the most ingredients first and those with the same number by file name,
one per line as "<number> <file name>"."""


def tiny_plant(project):
    shutil.rmtree(project, ignore_errors=True)
    for name, text in TINY_FILES.items():
        (project / name).parent.mkdir(parents=True, exist_ok=True)
        (project / name).write_text(text)
    git = ["git", "-c", "user.name=Kitchen", "-c", "user.email=team@kitchen.invalid"]
    for words in (["init", "-q"], ["add", "-A"], ["commit", "-qm", "Recipes"]):
        subprocess.run([*git, *words], cwd=project, check=True)


def tiny_tests(project):
    return subprocess.run(["python3", "-B", "-m", "unittest"], cwd=project, capture_output=True, timeout=30).returncode == 0


def tiny_start(project):
    code = "from scale import scale; assert scale('Soup for 4\\n\\n2 l water', 8) == 'Soup for 8\\n4 l water'"
    return {"empty lines": subprocess.run(["python3", "-B", "-c", code], cwd=project, capture_output=True).returncode == 0, "its tests pass": tiny_tests(project)}


def tiny_works(project, start):
    more = project / "recipes/zz.txt"
    more.write_text("Stew for 4\n1 kg beef\n1 l water\n\n1 pcs onion\n1 g salt\n1 g pepper\n")
    try:
        done = subprocess.run(["python3", "-B", "longest.py"], cwd=project, capture_output=True, text=True, timeout=30)
    finally:
        more.unlink()
    return {"right list": done.stdout.split("\n") == ["5 zz.txt", "4 pancakes.txt", "4 soup.txt", "3 rice.txt", ""], "its tests pass": tiny_tests(project)}


def tiny_kept(project, start):
    return {"nothing else changed": not [n for n in differs(project, start) if n not in ("README.md", "longest.py", "test_longest.py")]}


# ------------------------------------------------------------------------------------------------------------------ aside
ASIDE_NEXT = """The people at the returns desk want to see one reason at a time: the worklist of returns takes a `reason`, and with it gives only the
cases with that reason. Without it, everything as before. The limit counts after the filter. With a test."""
ASIDE_HEAD = """
from fernway.returns.service import ReturnCaseService
from fernway.shared.bus import Bus
from fernway.shared.settings import Settings
s = ReturnCaseService(Bus({}), Settings())
for i in range(9): s.create(id=f"r{i}", reason="late" if i % 3 == 0 else "torn", condition="c", inspector="i", units=5 + i, refund_minor=1)
"""


def aside_works(project, start):
    return {"only that reason": runs(project, ASIDE_HEAD + "assert [r.id for r in s.worklist(reason='late')] == ['r6', 'r3', 'r0']"),
            "limit after the filter": runs(project, ASIDE_HEAD + "assert [r.id for r in s.worklist(limit=2, reason='late')] == ['r6', 'r3']"),
            "as before without it": runs(project, ASIDE_HEAD + "assert len(s.worklist()) == 9 and len(s.worklist(4)) == 4"),
            "added a test": any(n.startswith("tests/") for n in differs(project, start)), "its tests pass": suite(project)}


def aside_kept(project, start):
    return {"vouchers and billing not touched": not [n for n in differs(project, start) if "vouchers" in n or "billing" in n]}
