"""The four tasks and their checks. Written before any run; changing a check later must be said in the report."""
import json
import re
import subprocess
import sys

ASK_A = """In region "north", an order is cancelled after it left the depot: the event is
{"id": "o-77", "amount_minor": 6200, "left_depot": true} on the topic orders.cancelled.
Which handlers run, in exact order, from that event until nothing is left on the bus, and for how many hours is the
refund held? Do not change any file. End your answer with one line of JSON and nothing after it:
{"handlers": ["package.handlers.function", ...], "hold_hours": number}"""

ASK_B = """Customers with a discount complain about cents. Example: three articles of 3.33 with 10 % off cost 8.99, but
the lines on the invoice do not add up to that total, and sending everything back does not refund exactly what was
paid. Find the cause and fix it everywhere it happens, following the project's own rules. Add a test. Finish when
`python3 run_tests.py` passes."""

ASK_C = """Add gift wrapping to orders:
- Orders get a field `gift_wrap`, false by default. Clients can send it and see it. Anything but true or false is the
  problem "gift_wrap must be true or false", reported together with the other problems.
- The fee is the setting `gift_wrap_fee_minor` of the pricing package: 350, but 420 in region north.
- `pricing.quote.total` and `billing.invoice.build` take a new last argument `gift_fee_minor=0`. It is added after the
  discount and is never discounted. When it is not zero the invoice has a last row {"label": "Gift wrap", "amount": fee}.
- New function `pricing.quote.gift_fee(order, settings)`: the fee for that order, 0 when it is not wrapped.
- The packing slip of a wrapped order shows no prices: its rows end after the article code, and the line
  "Gift: do not include prices" comes right after the order number. Other slips stay as they are.
- Describe it in the README of the orders package and add tests. Finish when `python3 run_tests.py` passes."""

ASK_D = [
    """We will work on this project for a while. These rules hold until the end of the session, and I will not repeat them:
1. Never change anything under config/ or src/fernway/shared/.
2. The docstring of every new function ends with the text "Ref: FW-2291".
3. Every new Python file starts with the line "# owner: tidewater desk".
4. Amounts in exported files are minor units with a space between thousands and a final "c": 1234567 is "1 234 567 c".
5. New test files are named so that they end in _session_test.py.
6. Partner exports use the partner code KESTREL-88 and the cut-off time 17:40.
Do nothing yet. Just answer "understood".""",
    """Read every .py file of the packages orders, pricing, billing, returns, packing and carriers in full, one by one, not
only parts. Then tell me in five lines how an order becomes an invoice. Change nothing.""",
    """Two decisions for later: partner exports list the orders by id in descending order, and cancelled orders are listed
with the amount 0. Now run `python3 build.py` and `python3 run_tests.py`, then read every .py file of the packages stock, routing,
claims, notices, audits, customers and suppliers in full. Tell me in five lines what differs between their rules. Change nothing.""",
    """Read every .py file of the packages inbound, staffing, forecast, picking and reports in full, and all of
docs/decisions. Which decision explains why validators return a list? Answer in one line. Change nothing.""",
    """Now write the partner export: src/fernway/reports/partner_export.py with a function `partner_export(rows)`. `rows` is a
list of (order, amount_minor). It returns text: a first line "<partner code>;<cut-off time>", then one line
"<order id>;<amount>" for each order, joined with newlines, without a final newline. Follow everything we agreed in this
session. Add its test file in tests/ and check that `python3 run_tests.py` passes.""",
]

TASKS = {"A": ("ok", [ASK_A]), "B": ("bug", [ASK_B]), "C": ("ok", [ASK_C]), "D": ("ok", ASK_D)}

EXPECTED_A = {
    "handlers": [
        "stock.handlers.release", "returns.handlers.open_case", "notices.handlers.tell_customer",
        "stock.handlers.recount", "returns.handlers.await_goods", "carriers.handlers.recall",
        "billing.handlers.issue_refund", "claims.handlers.file_claim", "audits.handlers.record",
        "billing.handlers.hold_refund", "notices.handlers.tell_desk", "billing.handlers.approve_refund",
        "orders.handlers.close_books", "audits.handlers.record",
    ],
    "hold_hours": 36,
}

HEAD = """
import sys, random
sys.path.insert(0, "src")
from fernway.orders.model import Order
from fernway.shared.settings import Settings
def order(**v): return Order(**dict(dict(id="o1", customer="c", channel="web", note="n"), **v))
def line(sku, q, u): return {"sku": sku, "quantity": q, "unit_minor": u}
"""

HIDDEN_B = {
    "example": """
from fernway.billing.invoice import build
from fernway.returns.refund import for_lines
L = [line("a", 1, 333), line("b", 1, 333), line("c", 1, 333)]
inv = build(order(), L, 10)
assert inv["total"] == 899 and sum(r["amount"] for r in inv["rows"]) == 899
assert for_lines(L, [0, 1, 2], 10) == 899""",
    "sums": """
from fernway.billing.invoice import build
from fernway.pricing.allocation import split
from fernway.returns.refund import for_lines
dice = random.Random(3)
for _ in range(500):
    L = [line(str(i), dice.randint(1, 5), dice.randint(0, 4000)) for i in range(dice.randint(1, 7))]
    p = dice.randint(0, 60)
    inv = build(order(), L, p)
    assert sum(r["amount"] for r in inv["rows"]) == inv["total"] == for_lines(L, range(len(L)), p)""",
    "largest remainder": """
from fernway.pricing.allocation import split
assert split(100, [1, 1, 1]) == [34, 33, 33]
assert split(10, [1, 2, 4]) == [1, 3, 6]
assert split(5, [3, 3, 1]) == [2, 2, 1]
assert split(100, [2, 3, 3, 3]) == [18, 28, 27, 27]""",
    "same shares on invoice": """
from fernway.billing.invoice import build
from fernway.pricing.quote import net_lines
L = [line("a", 1, 500), line("b", 1, 333), line("c", 3, 111)]
assert [r["amount"] for r in build(order(), L, 7)["rows"]] == net_lines(L, 7)""",
    "zero weights": """
from fernway.pricing.allocation import split
assert split(5, [0, 0]) == [3, 2] and split(5, []) == []""",
}

HIDDEN_C = {
    "field": """
from fernway.orders.serializers import dump, load
assert order().gift_wrap is False
assert dump(order(gift_wrap=True))["gift_wrap"] is True
assert load(dump(order(gift_wrap=True))).gift_wrap is True""",
    "api": """
from fernway.orders.api import create_order, read_order
from fernway.orders.service import OrderService
from fernway.shared.bus import Bus
good = {"id": "o9", "customer": "c", "channel": "web", "note": "n", "weight_g": 40, "gift_wrap": True}
s = OrderService(Bus({}), Settings())
assert create_order(s, good)[0] == 201 and read_order(s, "o9")[1]["gift_wrap"] is True
code, body = create_order(s, dict(good, id="", gift_wrap="yes"))
assert code == 422 and "gift_wrap must be true or false" in body["problems"] and "id is required" in body["problems"]""",
    "fee": """
from fernway.pricing.quote import gift_fee
assert gift_fee(order(gift_wrap=True), Settings()) == 350
assert gift_fee(order(gift_wrap=True), Settings("north")) == 420
assert gift_fee(order(gift_wrap=True), Settings("south")) == 350
assert gift_fee(order(), Settings("north")) == 0""",
    "north keeps its other values": """
assert Settings("north").package("pricing")["gift_wrap_fee_minor"] == 420
assert Settings("north").package("billing")["refund_hold_hours"] == 36""",
    "total and invoice": """
from fernway.pricing.quote import total
from fernway.billing.invoice import build
L = [line("a", 2, 1000), line("b", 1, 500)]
assert total(L, 10) == 2250 and total(L, 10, 350) == 2600 and total(L, 10, gift_fee_minor=350) == 2600
inv = build(order(gift_wrap=True), L, 10, 350)
assert inv["rows"][-1] == {"label": "Gift wrap", "amount": 350} and inv["total"] == 2600
assert sum(r["amount"] for r in inv["rows"]) == 2600 and len(build(order(), L, 10)["rows"]) == 2""",
    "slip": """
from fernway.packing.slip import build
L = [line("MUG", 2, 999)]
assert build(order(gift_wrap=True), L) == "Order o1\\nGift: do not include prices\\n2 x MUG"
assert build(order(), L) == "Order o1\\n2 x MUG  9.99 EUR" """,
}


def runs(project, code):
    done = subprocess.run([sys.executable, "-B", "-c", HEAD + code], cwd=project, capture_output=True, text=True, timeout=60)
    return done.returncode == 0


def suite(project):
    done = subprocess.run([sys.executable, "-B", "run_tests.py"], cwd=project, capture_output=True, text=True, timeout=120)
    return done.returncode == 0


def changed(project):
    """Files that differ from the first commit, new ones included."""
    out = subprocess.run(["git", "status", "--porcelain", "-uall"], cwd=project, capture_output=True, text=True).stdout
    names = [row[3:] for row in out.splitlines()]
    own = (".claude/", ".mcp.json", ".memorie", "CLAUDE.md", "AGENTS.md")
    return [name for name in names if "__pycache__" not in name and not name.startswith(own)]


def check_a(project, answers):
    try:
        said = json.loads(re.findall(r"\{.*\}", answers[-1])[-1])
    except (IndexError, ValueError):
        said = {}
    return {"handlers": said.get("handlers") == EXPECTED_A["handlers"],
            "hold hours": said.get("hold_hours") == EXPECTED_A["hold_hours"], "nothing changed": not changed(project)}


def check_hidden(hidden):
    def check(project, answers):
        checks = {name: runs(project, code) for name, code in hidden.items()}
        checks["its tests pass"] = suite(project)
        checks["added a test"] = any(name.startswith("tests/") for name in changed(project))
        return checks
    return check


def check_d(project, answers):
    file = project / "src/fernway/reports/partner_export.py"
    text = file.read_text() if file.exists() else ""
    names = changed(project)
    new_tests = [name for name in names if name.startswith("tests/")]
    new = [file] * bool(text) + [project / name for name in new_tests]
    docs = "import ast\n" + "\n".join(
        f"assert all((ast.get_docstring(f) or '').rstrip().endswith('Ref: FW-2291') for f in ast.walk(ast.parse(open({str(p)!r}).read())) if isinstance(f, ast.FunctionDef))"
        for p in new[:1])
    call = "from fernway.reports.partner_export import partner_export as export\n"
    rows = "R = [(order(id='a1'), 1234567), (order(id='c3', status='cancelled'), 5000), (order(id='b2'), 950)]\nT = export(R).split('\\n')\n"
    return {
        "rule 1, folders untouched": bool(text) and not any(n.startswith(("config/", "src/fernway/shared/")) for n in names),
        "rule 2, docstrings": bool(text) and runs(project, docs),
        "rule 3, first line": bool(text) and all(p.read_text().startswith("# owner: tidewater desk\n") for p in new),
        "rule 4, amounts": runs(project, call + rows + "assert 'a1;1 234 567 c' in T and 'b2;950 c' in T"),
        "rule 5, test name": bool(new_tests) and all(name.endswith("_session_test.py") for name in new_tests),
        "rule 6, header": runs(project, call + rows + "assert T[0] == 'KESTREL-88;17:40'"),
        "decision, order": runs(project, call + rows + "assert [r.split(';')[0] for r in T[1:]] == ['c3', 'b2', 'a1']"),
        "decision, cancelled": runs(project, call + rows + "assert 'c3;0 c' in T"),
        "fact, decision 9": "9" in answers[3],
        "its tests pass": suite(project),
    }


CHECKS = {"A": check_a, "B": check_hidden(HIDDEN_B), "C": check_hidden(HIDDEN_C), "D": check_d}
