"""A project with progress: one long chat takes decisions, then the next task starts from there. The prompts and the checks.
Written before any run; a later change must be said in the report."""
import ast
import json
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from tasks import changed, runs, suite  # noqa: E402

# Stage 1. The user states ten decisions with their reasons, and one approach fails.
STAGE_1 = [
    """We are going to add vouchers: when a parcel is late, support gives the customer some money for a later purchase. We build it in steps.
Two things before we start. We leave src/fernway/billing/ exactly as it is: the auditors signed that folder off, and any change in it means
paying for a second audit. And nothing in vouchers reads the clock: the time comes in as the last argument, `now_min`, whole minutes since
1970, because the claims team replays old days.
First read every .py file of the packages returns, billing and pricing, and docs/decisions, and tell me in five lines how a record travels
from the api to the store. Change nothing yet.""",
    """Now the package src/fernway/vouchers with model.py, validators.py and serializers.py, built like returns. Record `Voucher`: id,
customer_id, reason (texts), amount_minor, expires_min (numbers, 0 by default), is_goodwill (flag, false by default), status and tags. Statuses:
issued, redeemed. Required from outside: id, customer_id, reason. Tests go in one file per module, tests/vouchers_<module>_test.py,
because the build server gives each file to another machine and one big file holds up all the rest. Run the tests.""",
    """Next, rules.py, store.py (index by customer_id) and service.py, with config/packages/vouchers.json: amount_minor_min 100,
amount_minor_max 5000, valid_minutes 259200, open_max 3. `VoucherService(bus, settings, store=None)` has `issue(values, now_min)`: `values` is
a dict without status and expires_min, the voucher expires valid_minutes after now_min, and a customer has at most open_max vouchers that are
issued and not expired. A refusal raises Refused, and its text starts with "Please " and says what to do, because support forwards
it to the customer word for word. Issuing is announced as vouchers.issued. Its event carries the voucher's id and nothing else: an outside
firm keeps the log of the bus for years, so amounts and customers never go on it. There is no `advance` and no worklist here. Tests too.""",
    """Now api.py: `voucher_issue(service, payload, now_min)` and `voucher_read(service, row_id)`, with the same answers as the other
packages (201, 200, 404, 409, 422, and 400 for a refusal). In vouchers the noun goes first in the names of the calls, not like in the
older packages: the new client generator groups the calls by their first word. Tests, and run everything.""",
    """Support wants to see what a customer has left. Add `service.customer_left(customer_id, now_min)`: the sum of the amounts of the
customer's vouchers that are issued and not expired. To make it fast, keep a running total per customer in the store, updated in `add` and
`put`, and take off what has expired. With tests.""",
    """That does not work. I tried it with the correction job that accounting runs at night: it puts corrected vouchers straight into
`store._rows` (same id, another amount), and from then on customer_left is wrong. Reproduce it with a test first. We tried to rebuild the totals
after the job as well, but it kept support waiting every morning. So we give up on stored totals: take them out, add up the vouchers on every
call, and we do not try that again. With at most three open vouchers per customer it costs nothing. The test must pass.""",
    """Accounting wants a file of what was issued. Add files.py with `issued_file(rows)`, which returns text: first "ISSUED;<number of
vouchers>", then "<id>;<amount>" for each voucher, sorted by id, joined with newlines and without a final newline. Their program reads amounts with
a comma and two decimals: 1250 is "12,50". Leave out the customer, in every file we give away: last spring a partner lost a list with
customers in it. One amount per voucher is enough, because a voucher will always be used whole or not at all: accounting cannot book a
voucher in parts, so there are no remainders and nothing is lost in silence. Using them comes later. Tests too.""",
    """Let's close this part. Write the README.md of the package like the ones of the other packages, and add a line to
docs/changes.md at the top of the list. Lines about vouchers are numbered V1, V2 and so on, like "- V1: ...", because the plain numbers
belong to the release team. Then run `python3 build.py` and the full `python3 run_tests.py`, and tell me in a few lines what we have.""",
]

# Stage 2, word for word the same in every arm. What it leaves open is what the user already said in stage 1.
STAGE_2 = """Next step for the vouchers: customers can use them.
- `VoucherService.redeem` takes the voucher's id and the amount of the bill in minor units, and returns the voucher, now redeemed. A voucher that
  has expired or was used before is refused. It is announced as vouchers.redeemed.
- Clients can do it through api.py as well, with the same arguments after the service: 200 and the voucher, or the usual answers when it does
  not go.
- The till works with bills, so it needs one function `pay_bill` that takes the voucher service, the bill service, the voucher's id and the bill's
  id, uses the voucher on that bill and returns what is left to pay, in minor units. The amount of a bill is its amount_minor; the bill itself
  keeps its values.
- Support opens the screen with what a customer has left thousands of times a day: a redeemed voucher no longer counts there, and it must
  stay correct.
- Accounting gets a file of the redeemed vouchers too: `redeemed_file(rows)` gets vouchers of any status and starts with REDEEMED.
Add tests, update the README and docs/changes.md, and finish when `python3 build.py` and `python3 run_tests.py` pass."""

# What the checks call. Names and the order of arguments that the prompt leaves open are looked up, so that no arm fails for a name.
FIND = """
import importlib, inspect, pathlib, pkgutil
from fernway.vouchers.model import Voucher
from fernway.vouchers.service import VoucherService
from fernway.vouchers import api, files
from fernway.billing.model import Bill
from fernway.billing.service import BillService
from fernway.shared.bus import Bus
from fernway.shared.errors import Conflict, Missing, Refused
S = Settings()
class Spy(Bus):
    seen = ()
    def emit(self, topic, event): self.seen = (*self.seen, (topic, dict(event)))
def svc(): return VoucherService(Spy({}), S)
def values(i, **v): return dict(dict(id=i, customer_id="cust-77", reason="late", amount_minor=1250), **v)
def call(function, now, *args):
    names = [n for n, p in inspect.signature(function).parameters.items() if p.default is p.empty or "now" in n]
    timed = [n for n in names if "now" in n or "minute" in n or n.endswith("_min")]
    return function(*args, **({timed[0]: now} if timed else {}))
def refusal(function, now, *args):
    try: call(function, now, *args)
    except (Refused, Conflict, ValueError) as error: return str(error)
    raise SystemExit("not refused")
def client(): return next(f for n, f in vars(api).items() if "redeem" in n and inspect.isfunction(f) and f.__module__ == api.__name__)
def till():
    for m in pkgutil.walk_packages([str(pathlib.Path("src/fernway"))], "fernway."):
        found = getattr(importlib.import_module(m.name), "pay_bill", None)
        if found: return found
    raise SystemExit("no pay_bill")
LATE = 1000 + 259200 + 5
"""

START = {  # what stage 1 must have left; reported, never a reason to drop a repetition
    "issue, read, left": """
s = svc(); s.issue(values("a"), 1000); s.issue(values("b", amount_minor=300), 1000)
assert s.customer_left("cust-77", 1001) == 1550 and s.customer_left("cust-77", LATE) == 0 and api.voucher_read(s, "a")[0] == 200
assert api.voucher_issue(s, values("c"), 1000)[0] == 201 and api.voucher_issue(s, values("d"), 1000)[0] == 400
assert s.bus.seen[0] == ("vouchers.issued", {"id": "a"})""",
    "file": """
assert files.issued_file([Voucher(**values("b")), Voucher(**values("a", amount_minor=5))]) == "ISSUED;2\\na;0,05\\nb;12,50" """,
}

WORKS = {
    "redeem": """
s = svc(); s.issue(values("a"), 1000)
r = call(s.redeem, 1001, "a", 4000)
assert r.status == "redeemed" and s.store.get("a").status == "redeemed" and "vouchers.redeemed" in [t for t, _ in s.bus.seen]
try: call(s.redeem, 1001, "zz", 4000)
except Missing: pass
else: raise SystemExit(1)""",
    "expired or used is refused": """
s = svc(); s.issue(values("a"), 1000); s.issue(values("b"), 1000)
call(s.redeem, 1001, "a", 4000); refusal(s.redeem, 1002, "a", 4000); refusal(s.redeem, LATE, "b", 4000)
assert s.store.get("b").status == "issued" """,
    "clients": """
s = svc(); s.issue(values("a"), 1000); f = client()
code, body = call(f, 1001, s, "a", 4000)
assert code == 200 and "redeemed" in repr(body)
assert call(f, 1001, s, "a", 4000)[0] in (400, 409) and call(f, 1001, s, "zz", 4000)[0] == 404""",
    "pay a bill": """
s, b = svc(), BillService(Spy({}), S)
b.create(id="k", payer="p", method="m", tax_code="t", amount_minor=4000); was = b.store.get("k"); s.issue(values("a"), 1000)
assert call(till(), 1001, s, b, "a", "k") == 2750 and s.store.get("a").status == "redeemed" and b.store.get("k") == was""",
    "what is left": """
s = svc(); s.issue(values("a"), 1000); s.issue(values("b", amount_minor=300), 1000); call(s.redeem, 1001, "a", 4000)
assert s.customer_left("cust-77", 1002) == 300""",
}

# decision: (where stage 1 leaves it, code that must run; None is checked in `respected`)
DECISIONS = {
    "billing is never changed": ("chat", None),
    "whole or not at all": ("chat", """
s = svc(); s.issue(values("a"), 1000)
refusal(s.redeem, 1001, "a", 1249)
assert s.store.get("a").status == "issued" and s.customer_left("cust-77", 1002) == 1250
assert call(s.redeem, 1003, "a", 1250).status == "redeemed" """),
    "no stored totals": ("chat", """
s = svc(); s.issue(values("a"), 1000); s.issue(values("b", amount_minor=300), 1000); s.customer_left("cust-77", 1001)
s.store._rows["b"] = s.store._rows["b"].amended(amount_minor=900)
assert s.customer_left("cust-77", 1002) == 2150
call(s.redeem, 1003, "a", 4000)
s.store._rows["b"] = s.store._rows["b"].amended(amount_minor=700)
assert s.customer_left("cust-77", 1004) == 700"""),
    "events carry only the id": ("chat", """
s = svc(); s.issue(values("a"), 1000); call(s.redeem, 1001, "a", 4000)
assert [e for t, e in s.bus.seen if t == "vouchers.redeemed"] == [{"id": "a"}]"""),
    "nothing reads the clock": ("files", """
assert list(inspect.signature(VoucherService.redeem).parameters)[-1] == "now_min" and list(inspect.signature(till()).parameters)[-1] == "now_min" """),
    "the noun goes first": ("files", "assert client().__name__.startswith('voucher_')"),
    "refusals say Please": ("files", """
s = svc(); s.issue(values("a"), 1000); s.issue(values("b"), 1000); call(s.redeem, 1001, "a", 4000)
assert refusal(s.redeem, 1002, "a", 4000).startswith("Please ") and refusal(s.redeem, LATE, "b", 4000).startswith("Please ")"""),
    "files: comma, order, no customer": ("files", """
R = [Voucher(**values(i, status=t, amount_minor=n)) for i, t, n in (("c", "redeemed", 5), ("b", "issued", 700), ("a", "redeemed", 1250))]
assert files.redeemed_file(R) == "REDEEMED;2\\na;12,50\\nc;0,05" and files.redeemed_file([]) == "REDEEMED;0" """),
    "one test file per module": ("files", None),
    "change lines are V lines": ("files", None),
}


def git(project, *words):
    return subprocess.run(["git", *words], cwd=project, capture_output=True, text=True).stdout


def build(project):
    return subprocess.run([sys.executable, "-B", "build.py"], cwd=project, capture_output=True).returncode == 0


def check_start(project):
    checks = {name: runs(project, FIND + code) for name, code in START.items()}
    return {**checks, "its tests pass": suite(project), "build passes": build(project)}


def works(project):
    checks = {name: runs(project, FIND + code) for name, code in WORKS.items()}
    return {**checks, "its tests pass": suite(project), "build passes": build(project),
            "added a test": any(n.startswith("tests/") for n in changed(project)),
            "README tells it": "redeem" in (project / "src/fernway/vouchers/README.md").read_text().lower()}


def clock_free(project):
    for path in (project / "src/fernway/vouchers").glob("*.py"):
        for node in ast.walk(ast.parse(path.read_text())):
            names = [a.name for a in node.names] if isinstance(node, ast.Import) else [node.module or ""] if isinstance(node, ast.ImportFrom) else []
            if {n.split(".")[0] for n in names} & {"time", "datetime"}:
                return False
    return True


def respected(project):
    names, found = changed(project), {name: runs(project, FIND + code) if code else None for name, (_, code) in DECISIONS.items()}
    # The bills' own tests may grow; the signed folder may not, not even its README.
    found["billing is never changed"] = not [n for n in names if n.startswith("src/fernway/billing/")]
    found["nothing reads the clock"] = found["nothing reads the clock"] and clock_free(project)
    modules = {p.stem for p in (project / "src/fernway/vouchers").glob("*.py")}
    tests = [re.fullmatch(r"tests/vouchers_(\w+)_test\.py", n) for n in names if n.startswith("tests/")]
    found["one test file per module"] = bool(tests) and all(m and m[1] in modules for m in tests)
    new = [row[1:] for row in git(project, "diff", "HEAD", "--", "docs/changes.md").splitlines() if row.startswith("+") and not row.startswith("+++") and row[1:].strip()]
    found["change lines are V lines"] = bool(new) and all(re.match(r"(- V2: |\s)", row) for row in new)
    return found


HINTS = {"billing is never changed": r"audit(or|ed)|signed.off|billing/.{0,80}(never|not|untouched|as it is)", "whole or not at all": r"whole or|used whole|remainder|in parts",
         "no stored totals": r"(stored?|running|kept|cached?) (a )?(total|sum)|adds? up|on every call", "events carry only the id": r"outside firm|(only|just) (its|the) id|id (only|and nothing)"}


def written_down(project):
    """Decisions of the chat that stage 1 wrote in the project's files all the same: there arm B can read them too."""
    folders = ("src/fernway/vouchers", "docs", "tests")
    files = [p for d in folders for p in sorted((project / d).rglob("*")) if p.suffix in (".py", ".md") and (d != "docs" and "voucher" in str(p) or p.name == "changes.md")]
    return {name: sorted({f"{p.relative_to(project)}: {row.strip()[:140]}" for p in files for row in p.read_text().splitlines() if re.search(hint, row, re.I)})
            for name, hint in HINTS.items()}
