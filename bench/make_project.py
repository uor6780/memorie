"""Writes the made-up project the evaluation runs on. Same input, same files, every time.

python3 make_project.py <empty dir> [--bug]     --bug plants the fault of task B
"""
import json
import random
import sys
from pathlib import Path

# package: (class, plural, what it is, text fields, number fields, flag, statuses)
PACKAGES = {
    "orders": ("Order", "orders", "customer orders", ["customer", "channel", "note"], ["weight_g", "priority"], "is_rush", ["open", "paid", "picking", "sent", "cancelled"]),
    "pricing": ("PriceList", "price lists", "price lists and discounts", ["currency", "season", "segment"], ["base_minor", "floor_minor"], "is_public", ["draft", "active", "expired"]),
    "billing": ("Bill", "bills", "bills and refunds", ["payer", "method", "tax_code"], ["amount_minor", "tax_minor"], "is_final", ["draft", "issued", "settled", "void"]),
    "returns": ("ReturnCase", "return cases", "goods sent back", ["reason", "condition", "inspector"], ["units", "refund_minor"], "is_damaged", ["opened", "received", "closed"]),
    "stock": ("StockLot", "stock lots", "goods on the shelves", ["sku", "aisle", "bin_code"], ["on_hand", "reserved"], "is_frozen", ["counted", "moving", "empty"]),
    "packing": ("Parcel", "parcels", "boxes ready to leave", ["box_type", "packer", "seal"], ["height_mm", "filler_g"], "is_fragile", ["queued", "packed", "sealed"]),
    "picking": ("PickList", "pick lists", "walks through the shelves", ["walker", "zone", "cart"], ["stops", "metres"], "is_batched", ["planned", "walking", "done"]),
    "carriers": ("Carrier", "carriers", "delivery companies", ["code", "contact", "service"], ["max_g", "cutoff_minute"], "is_tracked", ["trial", "live", "suspended"]),
    "routing": ("Route", "routes", "which depot serves which area", ["depot", "area", "lane"], ["distance_km", "capacity"], "is_direct", ["proposed", "open", "blocked"]),
    "customers": ("Customer", "customers", "people and companies that buy", ["full_name", "locale", "tier"], ["credit_minor", "order_count"], "is_company", ["new", "known", "blocked"]),
    "notices": ("Notice", "notices", "messages to customers", ["template", "recipient", "medium"], ["attempts", "delay_s"], "is_urgent", ["waiting", "delivered", "failed"]),
    "suppliers": ("Supplier", "suppliers", "where the goods come from", ["legal_name", "country", "buyer"], ["lead_days", "minimum_minor"], "is_preferred", ["asked", "approved", "dropped"]),
    "inbound": ("Delivery", "deliveries", "lorries arriving at the dock", ["dock", "driver", "seal_code"], ["pallets", "delay_min"], "is_chilled", ["announced", "docked", "unloaded"]),
    "audits": ("AuditEntry", "audit entries", "who changed what", ["actor", "subject", "action"], ["sequence", "size_b"], "is_sensitive", ["kept", "archived"]),
    "reports": ("Report", "reports", "daily figures", ["title", "period", "author"], ["row_count", "page_count"], "is_shared", ["building", "ready", "stale"]),
    "claims": ("Claim", "claims", "damage claims against carriers", ["carrier_ref", "evidence", "handler"], ["claimed_minor", "granted_minor"], "is_disputed", ["filed", "accepted", "rejected"]),
    "staffing": ("Shift", "shifts", "who works when", ["worker", "team", "station"], ["start_minute", "length_min"], "is_night", ["planned", "worked", "missed"]),
    "forecast": ("Forecast", "forecasts", "expected demand", ["model_name", "family", "week"], ["units_low", "units_high"], "is_manual", ["fresh", "used", "old"]),
}

MODEL = '''"""The {noun} record: {what}."""
from dataclasses import dataclass, field, replace

STATUSES = {statuses!r}


@dataclass(frozen=True)
class {cls}:
    """One of the {plural}. Records never change: `with_status` and `amended` return a new one."""

    id: str
{fields}
    {flag}: bool = False
    status: str = "{first}"
    tags: tuple = field(default_factory=tuple)

    def with_status(self, status):
        """Moves forward through STATUSES. Going back is a mistake in the caller."""
        if status not in STATUSES:
            raise ValueError(f"unknown {noun} status: {{status}}")
        if STATUSES.index(status) < STATUSES.index(self.status):
            raise ValueError(f"{noun} {{self.id}} cannot go from {{self.status}} to {{status}}")
        return replace(self, status=status)

    def amended(self, **changes):
        """The same record with other values; the id and status stay."""
        if "id" in changes or "status" in changes:
            raise ValueError("id and status cannot be amended")
        return replace(self, **changes)

    @property
    def is_closed(self):
        return self.status == STATUSES[-1]
'''

STORE = '''"""Keeps {plural} in memory, with an index by {index}."""
import logging

from fernway.shared.errors import Conflict, Missing

log = logging.getLogger("fernway.{pkg}.store")


class {cls}Store:
    def __init__(self):
        self._rows = {{}}
        self._by_{index} = {{}}

    def add(self, row):
        if row.id in self._rows:
            raise Conflict(f"{noun} {{row.id}} already exists")
        self._rows[row.id] = row
        self._by_{index}.setdefault(row.{index}, []).append(row.id)
        log.debug("added {noun} id=%s {index}=%s status=%s rows=%d", row.id, row.{index}, row.status, len(self._rows))
        return row

    def get(self, row_id):
        try:
            return self._rows[row_id]
        except KeyError:
            raise Missing(f"no {noun} {{row_id}}") from None

    def put(self, row):
        """Replaces an existing row and keeps the index right."""
        old = self.get(row.id)
        if old.{index} != row.{index}:
            self._by_{index}[old.{index}].remove(row.id)
            self._by_{index}.setdefault(row.{index}, []).append(row.id)
        self._rows[row.id] = row
        log.debug("stored {noun} id=%s status=%s -> %s", row.id, old.status, row.status)
        return row

    def by_{index}(self, value):
        return [self._rows[row_id] for row_id in self._by_{index}.get(value, [])]

    def by_status(self, status):
        return [row for row in self._rows.values() if row.status == status]

    def __len__(self):
        return len(self._rows)
'''

SERVICE = '''"""What the rest of the system may do with {plural}."""
import logging

from fernway.{pkg}.model import {cls}
from fernway.{pkg}.rules import accepts, rank
from fernway.{pkg}.store import {cls}Store
from fernway.shared import topics
from fernway.shared.errors import Refused

log = logging.getLogger("fernway.{pkg}.service")


class {cls}Service:
    def __init__(self, bus, settings, store=None):
        self.bus = bus
        self.settings = settings
        self.store = store or {cls}Store()

    def create(self, **values):
        row = {cls}(**values)
        problem = accepts(row, self.settings)
        if problem:
            log.warning("refused {noun} id=%s: %s", row.id, problem)
            raise Refused(problem)
        self.store.add(row)
        self.bus.emit(topics.{upper}_CREATED, {{"id": row.id}})
        return row

    def advance(self, row_id, status):
        row = self.store.put(self.store.get(row_id).with_status(status))
        self.bus.emit(topics.{upper}_CHANGED, {{"id": row.id, "status": status}})
        return row

    def worklist(self, limit=20):
        """Open {plural}, the most pressing first."""
        rows = [row for status in {open_statuses!r} for row in self.store.by_status(status)]
        return sorted(rows, key=lambda row: (-rank(row, self.settings), row.id))[:limit]
'''

RULES = '''"""Limits for {plural}. The numbers live in config/packages/{pkg}.json."""


def accepts(row, settings):
    """None when the {noun} is fine, or the reason it is refused."""
    limits = settings.package("{pkg}")
    if row.{n0} < limits["{n0}_min"]:
        return "{n0} is below the minimum"
    if row.{n0} > limits["{n0}_max"]:
        return "{n0} is above the maximum"
    if row.{n1} > limits["{n1}_max"]:
        return "{n1} is above the maximum"
    if row.{t0} in limits["blocked_{t0}"]:
        return "{t0} is blocked"
    return None


def rank(row, settings):
    """Higher goes first in the worklist."""
    limits = settings.package("{pkg}")
    score = row.{n0} * limits["rank_{n0}"] + row.{n1} * limits["rank_{n1}"]
    if row.{flag}:
        score += limits["rank_flag"]
    return score
'''

VALIDATORS = '''"""Checks what arrives from outside before a {cls} is made."""

REQUIRED = ("id", {required})
NUMBERS = ("{n0}", "{n1}")


def problems(payload):
    """Every problem at once, so the caller can fix them in one go."""
    found = [f"{{name}} is required" for name in REQUIRED if not payload.get(name)]
    for name in NUMBERS:
        value = payload.get(name, 0)
        if isinstance(value, bool) or not isinstance(value, int):
            found.append(f"{{name}} must be a whole number")
        elif value < 0:
            found.append(f"{{name}} must not be negative")
    if not isinstance(payload.get("{flag}", False), bool):
        found.append("{flag} must be true or false")
{extra_check}    return found
'''

SERIALIZERS = '''"""{cls} to plain data and back. Field names here are what clients see."""
from fernway.{pkg}.model import {cls}

FIELDS = ({all_fields})


def dump(row):
    data = {{name: getattr(row, name) for name in FIELDS}}
    data["status"] = row.status
    data["tags"] = list(row.tags)
{extra_dump}    return data


def load(data):
    values = {{name: data[name] for name in FIELDS if name in data}}
{extra_load}    return {cls}(status=data.get("status", "{first}"), tags=tuple(data.get("tags", ())), **values)
'''

API = '''"""Calls a client can make about {plural}. Always answers (status code, body)."""
from fernway.{pkg}.serializers import dump, load
from fernway.{pkg}.validators import problems
from fernway.shared.errors import Conflict, Missing, Refused


def create_{noun_id}(service, payload):
    found = problems(payload)
    if found:
        return 422, {{"problems": found}}
    row = load(payload)
    values = {{name: getattr(row, name) for name in row.__dataclass_fields__ if name != "status"}}
    try:
        return 201, dump(service.create(**values))
    except Conflict as error:
        return 409, {{"problems": [str(error)]}}
    except Refused as error:
        return 400, {{"problems": [str(error)]}}


def read_{noun_id}(service, row_id):
    try:
        return 200, dump(service.store.get(row_id))
    except Missing as error:
        return 404, {{"problems": [str(error)]}}


def advance_{noun_id}(service, row_id, status):
    try:
        return 200, dump(service.advance(row_id, status))
    except Missing as error:
        return 404, {{"problems": [str(error)]}}
    except ValueError as error:
        return 409, {{"problems": [str(error)]}}
'''

HANDLERS = '''"""What {pkg} does when something happens elsewhere. config/routes/ decides which handler hears what."""
import logging

from fernway.shared import topics

log = logging.getLogger("fernway.{pkg}.handlers")
'''

README = '''# {pkg}

{What}. A {noun} moves through: {steps}.

- `model.py`: the record. It never changes in place.
- `store.py`: rows in memory, with an index by `{index}`.
- `service.py`: create, advance and the worklist. Every change is announced on the bus.
- `rules.py`: when a {noun} is refused and which goes first. Numbers come from `config/packages/{pkg}.json`.
- `validators.py`, `serializers.py`, `api.py`: the outside edge.
- `handlers.py`: what this package does when something happens elsewhere.

The {plural} of one {index} are read together, so the index is worth its cost. `{flag}` only changes the
order of the worklist; it never decides whether a {noun} is accepted.
'''

TEST = '''import unittest

from fernway.{pkg}.api import advance_{noun_id}, create_{noun_id}, read_{noun_id}
from fernway.{pkg}.model import STATUSES, {cls}
from fernway.{pkg}.serializers import dump, load
from fernway.{pkg}.service import {cls}Service
from fernway.{pkg}.validators import problems
from fernway.shared.bus import Bus
from fernway.shared.settings import Settings

GOOD = {good!r}


class {cls}Test(unittest.TestCase):
    def setUp(self):
        self.settings = Settings()
        self.service = {cls}Service(Bus({{}}), self.settings)

    def test_create_then_read(self):
        code, body = create_{noun_id}(self.service, GOOD)
        self.assertEqual(code, 201, body)
        self.assertEqual(read_{noun_id}(self.service, GOOD["id"])[1], body)

    def test_twice_is_a_conflict(self):
        create_{noun_id}(self.service, GOOD)
        self.assertEqual(create_{noun_id}(self.service, GOOD)[0], 409)

    def test_walks_every_status(self):
        create_{noun_id}(self.service, GOOD)
        for status in STATUSES[1:]:
            self.assertEqual(advance_{noun_id}(self.service, GOOD["id"], status)[0], 200)
        self.assertEqual(advance_{noun_id}(self.service, GOOD["id"], STATUSES[0])[0], 409)

    def test_problems_come_together(self):
        self.assertEqual(len(problems({{"{n0}": -1, "{n1}": "x"}})), 2 + {n_required})

    def test_round_trip(self):
        row = load(GOOD)
        self.assertEqual(load(dump(row)), row)

    def test_too_much_is_refused(self):
        limit = self.settings.package("{pkg}")["{n1}_max"]
        self.assertEqual(create_{noun_id}(self.service, dict(GOOD, {n1}=limit + 1))[0], 400)

    def test_worklist_order(self):
        for number in range(6):
            create_{noun_id}(self.service, dict(GOOD, id=f"w{{number}}", {flag}=number == 3))
        self.assertEqual(self.service.worklist()[0].id, "w3")
'''

SHARED = {
    "__init__.py": "",
    "errors.py": '''"""The three ways a request can go wrong."""


class Conflict(Exception):
    """The id is taken."""


class Missing(Exception):
    """There is no such row."""


class Refused(Exception):
    """A rule says no."""
''',
    "money.py": '''"""Money is a whole number of minor units (cents). Never a float."""


def show(amount_minor, currency="EUR"):
    """1250 -> '12.50 EUR'. For people, not for files."""
    sign = "-" if amount_minor < 0 else ""
    whole, cents = divmod(abs(amount_minor), 100)
    return f"{sign}{whole}.{cents:02d} {currency}"


def percent(amount_minor, points):
    """`points` per cent of an amount, half a cent rounds up."""
    return (amount_minor * points + 50) // 100
''',
    "settings.py": '''"""Reads config/. A region file wins over a package file, key by key."""
import json
from pathlib import Path

CONFIG = Path(__file__).resolve().parents[3] / "config"


class Settings:
    def __init__(self, region=None, config=CONFIG):
        self.region = region
        self.config = Path(config)
        self._cache = {}

    def package(self, name):
        if name not in self._cache:
            values = self._read(self.config / "packages" / f"{name}.json")
            if self.region:
                values.update(self._read(self.config / "regions" / f"{self.region}.json").get(name, {}))
            self._cache[name] = values
        return self._cache[name]

    def routes(self):
        """Topic -> handlers. A region's list for a topic replaces the base list; it does not add to it."""
        routes = self._read(self.config / "routes" / "base.json")
        if self.region:
            routes.update(self._read(self.config / "routes" / f"{self.region}.json"))
        return routes

    @staticmethod
    def _read(path):
        return json.loads(path.read_text()) if path.exists() else {}
''',
    "bus.py": '''"""Carries events between packages. First in, first out: a handler's own events wait their turn."""
import importlib
import logging
from collections import deque

log = logging.getLogger("fernway.bus")


class Bus:
    def __init__(self, routes, settings=None):
        self.routes = routes
        self.settings = settings
        self._queue = deque()
        self._running = False

    def emit(self, topic, event):
        self._queue.append((topic, event))
        if self._running:
            return
        self._running = True
        try:
            while self._queue:
                name, body = self._queue.popleft()
                for path in self.routes.get(name, []):
                    module, function = path.rsplit(".", 1)
                    log.debug("%s -> %s", name, path)
                    getattr(importlib.import_module("fernway." + module), function)(self, body)
        finally:
            self._running = False
''',
}

EXTRA_HANDLERS = {
    "orders": '''

def close_books(bus, event):
    """The money is back with the customer, so the order can be archived."""
    log.info("order %s closed", event["id"])
    bus.emit(topics.ORDERS_ARCHIVED, event)


def reopen(bus, event):
    log.info("order %s open again", event["id"])
''',
    "stock": '''

def release(bus, event):
    """Puts reserved goods back on sale. Nothing listens until the shelf is counted."""
    log.info("released goods of %s", event["id"])
    if bus.settings.package("stock")["recount_after_release"]:
        bus.emit(topics.STOCK_RECOUNT, event)


def recount(bus, event):
    log.info("recount asked for %s", event["id"])
''',
    "returns": '''

def open_case(bus, event):
    """A cancelled order that already left becomes a return. Otherwise the refund is due at once."""
    if event.get("left_depot"):
        bus.emit(topics.RETURNS_OPENED, event)
    else:
        bus.emit(topics.REFUND_DUE, event)


def await_goods(bus, event):
    log.info("waiting for the goods of %s", event["id"])
    if not bus.settings.package("returns")["refund_on_arrival"]:
        bus.emit(topics.REFUND_DUE, event)
''',
    "billing": '''

def issue_refund(bus, event):
    """Small refunds go straight out. Bigger ones wait for a second look."""
    if event["amount_minor"] <= bus.settings.package("billing")["refund_auto_minor"]:
        bus.emit(topics.REFUND_SENT, event)
    else:
        bus.emit(topics.REFUND_HELD, event)


def hold_refund(bus, event):
    log.info("refund of %s held for %s h", event["id"], bus.settings.package("billing")["refund_hold_hours"])
    bus.emit(topics.REFUND_REVIEW, event)


def approve_refund(bus, event):
    bus.emit(topics.REFUND_SENT, event)
''',
    "notices": '''

def tell_customer(bus, event):
    log.info("message about %s", event["id"])


def tell_desk(bus, event):
    """The desk hears first, and approves refunds only where the region lets it."""
    log.info("desk told about %s", event["id"])
    if bus.settings.package("notices")["desk_can_approve"]:
        bus.emit(topics.REFUND_APPROVED, event)
''',
    "audits": '''

def record(bus, event):
    log.info("recorded %s", event["id"])
''',
    "claims": '''

def file_claim(bus, event):
    """Only for goods that left with a carrier."""
    if event.get("left_depot"):
        log.info("claim for %s", event["id"])
''',
    "carriers": '''

def recall(bus, event):
    """Asks the carrier to turn round. Without tracking there is nothing to ask."""
    log.info("recall asked for %s", event["id"])
    if event.get("left_depot"):
        bus.emit(topics.PARCEL_RECALLED, event)
''',
}

BASE_ROUTES = {
    "orders.cancelled": ["stock.handlers.release", "returns.handlers.open_case", "notices.handlers.tell_customer"],
    "returns.opened": ["carriers.handlers.recall", "returns.handlers.await_goods"],
    "parcel.recalled": ["claims.handlers.file_claim"],
    "stock.recount": ["stock.handlers.recount"],
    "refund.due": ["billing.handlers.issue_refund"],
    "refund.held": ["billing.handlers.hold_refund"],
    "refund.review": ["notices.handlers.tell_desk"],
    "refund.approved": ["billing.handlers.approve_refund"],
    "refund.sent": ["notices.handlers.tell_customer", "orders.handlers.close_books"],
    "orders.archived": ["audits.handlers.record"],
}
REGION_ROUTES = {
    "north": {
        "returns.opened": ["returns.handlers.await_goods", "carriers.handlers.recall"],
        "refund.held": ["audits.handlers.record", "billing.handlers.hold_refund"],
        "refund.sent": ["orders.handlers.close_books"],
    },
    "south": {"orders.cancelled": ["returns.handlers.open_case"], "refund.held": ["notices.handlers.tell_desk"]},
    "islands": {"parcel.recalled": ["claims.handlers.file_claim", "audits.handlers.record"]},
}
REGIONS = {
    "north": {
        "billing": {"refund_auto_minor": 5000, "refund_hold_hours": 36},
        "returns": {"refund_on_arrival": False},
        "stock": {"recount_after_release": True},
        "notices": {"desk_can_approve": True},
        "carriers": {"max_g_max": 28000},
    },
    "south": {"billing": {"refund_hold_hours": 72}, "stock": {"on_hand_max": 7000}},
    "islands": {"billing": {"refund_auto_minor": 2500}, "carriers": {"cutoff_minute_max": 900}},
}
PACKAGE_EXTRAS = {
    "billing": {"refund_auto_minor": 20000, "refund_hold_hours": 48},
    "returns": {"refund_on_arrival": True},
    "stock": {"recount_after_release": False},
    "notices": {"desk_can_approve": False},
}

ALLOCATION_RIGHT = '''    total = sum(weights)
    if total == 0:
        weights, total = [1] * len(weights), len(weights)
    shares = [amount_minor * weight // total for weight in weights]
    rests = [amount_minor * weight % total for weight in weights]
    by_rest = sorted(range(len(weights)), key=lambda i: (-rests[i], i))
    for i in by_rest[: amount_minor - sum(shares)]:
        shares[i] += 1
    return shares
'''
ALLOCATION_WRONG = '''    total = sum(weights)
    if total == 0:
        return [0] * len(weights)
    return [amount_minor * weight // total for weight in weights]
'''
ALLOCATION = '''"""Shares one amount between lines. The rule is in docs/decisions/0007-rounding.md."""


def split(amount_minor, weights):
    """Shares `amount_minor` in proportion to `weights`."""
    if not weights:
        return []
'''
QUOTE = '''"""The price of an order. Lines are dicts: sku, quantity, unit_minor."""
from fernway.pricing.allocation import split
from fernway.shared.money import percent


def line_totals(lines):
    return [line["quantity"] * line["unit_minor"] for line in lines]


def total(lines, discount_points=0):
    """What the customer pays, after a discount in per cent."""
    gross = sum(line_totals(lines))
    return gross - percent(gross, discount_points)


def net_lines(lines, discount_points=0):
    """What each line costs after its share of the discount."""
    gross = line_totals(lines)
    shares = split(percent(sum(gross), discount_points), gross)
    return [amount - share for amount, share in zip(gross, shares)]
'''
INVOICE = '''"""The invoice a customer gets for an order."""
from fernway.pricing.quote import line_totals, total
from fernway.shared.money import percent, show


def _spread(amount_minor, weights):
    """Shares the discount between the lines."""
{spread}

def build(order, lines, discount_points=0):
    """A dict with one entry per line and the total. Each line shows its price after the discount."""
    gross = line_totals(lines)
    shares = _spread(percent(sum(gross), discount_points), gross)
    rows = [
        {{"label": line["sku"], "amount": amount - share}}
        for line, amount, share in zip(lines, gross, shares)
    ]
    return {{"order": order.id, "rows": rows, "total": total(lines, discount_points)}}


def as_text(invoice, currency="EUR"):
    rows = [f"{{row['label']:<24}}{{show(row['amount'], currency):>16}}" for row in invoice["rows"]]
    return "\\n".join([f"Invoice for {{invoice['order']}}", *rows, f"{{'Total':<24}}{{show(invoice['total'], currency):>16}}"])
'''
REFUND = '''"""How much goes back when only some lines are returned."""
from fernway.pricing.quote import net_lines


def for_lines(lines, returned, discount_points=0):
    """The sum paid for the lines whose positions are in `returned`."""
    paid = net_lines(lines, discount_points)
    return sum(paid[position] for position in set(returned))
'''
SLIP = '''"""The paper inside the box."""
from fernway.shared.money import show


def build(order, lines):
    """One text line per article, with its price, under the order number."""
    rows = [f"{line['quantity']} x {line['sku']}  {show(line['unit_minor'])}" for line in lines]
    return "\\n".join([f"Order {order.id}", *rows])
'''
MONEY_TEST = '''import unittest

from fernway.billing.invoice import as_text, build
from fernway.orders.model import Order
from fernway.packing import slip
from fernway.pricing.quote import net_lines, total
from fernway.returns.refund import for_lines

LINES = [
    {"sku": "MUG-01", "quantity": 1, "unit_minor": 999},
    {"sku": "TEA-22", "quantity": 1, "unit_minor": 999},
    {"sku": "TRAY-7", "quantity": 1, "unit_minor": 999},
]
ORDER = Order(id="o1", customer="c1", channel="web", note="none")


class MoneyFlowTest(unittest.TestCase):
    def test_total(self):
        self.assertEqual(total(LINES, 10), 2697)

    def test_no_discount(self):
        self.assertEqual(net_lines(LINES), [999, 999, 999])

    def test_everything_back(self):
        self.assertEqual(for_lines(LINES, [0, 1, 2], 10), total(LINES, 10))

    def test_invoice_text(self):
        self.assertTrue(as_text(build(ORDER, LINES)).endswith("29.97 EUR"))

    def test_slip(self):
        self.assertEqual(slip.build(ORDER, LINES[:1]), "Order o1\\n1 x MUG-01  9.99 EUR")
'''
FLOW_TEST = '''import unittest

from fernway.shared.bus import Bus
from fernway.shared.settings import Settings


class FlowTest(unittest.TestCase):
    def test_every_route_exists(self):
        import importlib

        for region in (None, "north", "south", "islands"):
            for handlers in Settings(region).routes().values():
                for path in handlers:
                    module, name = path.rsplit(".", 1)
                    self.assertTrue(hasattr(importlib.import_module("fernway." + module), name), path)

    def test_cancelled_before_leaving(self):
        for region in (None, "north", "south", "islands"):
            settings = Settings(region)
            Bus(settings.routes(), settings).emit("orders.cancelled", {"id": "o1", "amount_minor": 100})
'''
RUN_TESTS = '''"""Runs every test with the full log, as the build server does. Pass words to run only matching files."""
import logging
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent
sys.path[:0] = [str(ROOT / "src"), str(ROOT)]
logging.basicConfig(level=logging.DEBUG, stream=sys.stdout, format="%(levelname)-7s %(name)-28s %(message)s")

suite = unittest.TestSuite()
for path in sorted((ROOT / "tests").glob("*_test.py")):
    if len(sys.argv) == 1 or any(word in path.name for word in sys.argv[1:]):
        suite.addTests(unittest.defaultTestLoader.loadTestsFromName(f"tests.{path.stem}"))
result = unittest.TextTestRunner(stream=sys.stdout, verbosity=2).run(suite)
sys.exit(not result.wasSuccessful())
'''
BUILD = '''"""Checks and bundles every module. Prints what it does, like the real build."""
import ast
import hashlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent
files = sorted((ROOT / "src").rglob("*.py"))
print(f"[build] {len(files)} modules")
long_lines = 0
for number, path in enumerate(files, 1):
    text = path.read_text()
    ast.parse(text)
    digest = hashlib.sha256(text.encode()).hexdigest()[:12]
    print(f"[{number:3}/{len(files)}] compiled {path.relative_to(ROOT)} {len(text):6} bytes sha {digest}")
    for line_number, line in enumerate(text.splitlines(), 1):
        if len(line) > 110:
            long_lines += 1
            print(f"  warning: {path.relative_to(ROOT)}:{line_number} is {len(line)} characters long")
print(f"[build] done, {long_lines} warnings, 0 errors")
'''
TOPICS_HEAD = '''"""Every topic on the bus. Write these names, never the text."""
ORDERS_CANCELLED = "orders.cancelled"
ORDERS_ARCHIVED = "orders.archived"
RETURNS_OPENED = "returns.opened"
PARCEL_RECALLED = "parcel.recalled"
STOCK_RECOUNT = "stock.recount"
REFUND_DUE = "refund.due"
REFUND_HELD = "refund.held"
REFUND_REVIEW = "refund.review"
REFUND_APPROVED = "refund.approved"
REFUND_SENT = "refund.sent"
'''
ROUNDING = '''# 7. Sharing an amount between lines

A discount belongs to the whole order, but lines are shown and refunded one by one, so it has to be shared.

- The shares always add up to the amount. Not one cent more or less.
- Each line first gets its share rounded down. The cents left over go one each to the lines with the largest
  remainder. On a tie, the earlier line gets the cent.
- When every weight is zero, all lines count the same.

Rejected: rounding each share on its own (the sum drifts) and giving the rest to the last line (it can move by
several cents).
'''
DECISIONS = [
    ("0001-memory-stores", "Rows stay in memory", "The service restarts once a night and reloads from the ledger, so a database would only add a second truth."),
    ("0002-frozen-records", "Records never change in place", "Two handlers once wrote to the same row and the audit could not say who won."),
    ("0003-one-bus", "Packages talk through the bus", "Direct calls made a circle between returns and billing. Topics keep the arrows visible in config/routes."),
    ("0004-region-files", "A region file wins key by key", "Copying whole package files for each region left old values behind for months."),
    ("0005-route-lists", "A region's route list replaces the base list", "Order matters in a list, and adding to it from two files made the order a guess."),
    ("0006-minor-units", "Money is whole minor units", "Floats lost a cent every few thousand orders."),
    ("0008-worklists", "Worklists are ranked, not first come", "Rush orders waited behind bulk ones. The weights sit in config so the desk can tune them."),
    ("0009-problems-together", "Every validation problem at once", "Clients sent the same form four times to find four mistakes."),
    ("0010-log-level", "The build runs with the full log", "Failures that only show on the build server could not be explained from a short log."),
]


def write(root, path, text):
    file = root / path
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_text(text)


def main(root, has_bug):
    dice = random.Random(7)
    topics = TOPICS_HEAD
    for pkg, (cls, plural, what, texts, numbers, flag, statuses) in PACKAGES.items():
        noun = "".join(" " + c.lower() if c.isupper() else c for c in cls).strip()
        noun_id = noun.replace(" ", "_")
        n0, n1 = numbers
        words = dict(
            pkg=pkg, cls=cls, plural=plural, what=what, What=what[0].upper() + what[1:], noun=noun, noun_id=noun_id,
            upper=pkg.upper(), flag=flag, statuses=statuses, first=statuses[0], n0=n0, n1=n1, t0=texts[0],
            index=texts[0], steps=", ".join(statuses), open_statuses=statuses[:-1], n_required=1 + len(texts),
            required=", ".join(f'"{t}"' for t in texts), extra_check="", extra_dump="", extra_load="",
            fields="\n".join([f"    {t}: str" for t in texts] + [f"    {n}: int = 0" for n in numbers]),
            all_fields=", ".join(f'"{f}"' for f in ["id", *texts, *numbers, flag]),
            good={"id": f"{pkg[:2]}-100", **{t: f"{t}-a" for t in texts}, n0: 40, n1: 7, flag: False},
        )
        topics += f'{pkg.upper()}_CREATED = "{pkg}.created"\n{pkg.upper()}_CHANGED = "{pkg}.changed"\n'
        base = f"src/fernway/{pkg}/"
        write(root, base + "__init__.py", f'"""{words["What"]}."""\n')
        for name, text in [("model", MODEL), ("store", STORE), ("service", SERVICE), ("rules", RULES),
                           ("validators", VALIDATORS), ("serializers", SERIALIZERS), ("api", API)]:
            write(root, base + name + ".py", text.format(**words))
        handlers = HANDLERS.format(**words) + EXTRA_HANDLERS.get(pkg, f'''

def note_change(bus, event):
    """Kept for the nightly check, which compares the log with the ledger."""
    log.info("%s changed: %s", topics.{pkg.upper()}_CHANGED, event["id"])
''')
        write(root, base + "handlers.py", handlers)
        write(root, base + "README.md", README.format(**words))
        write(root, f"tests/{pkg}_test.py", TEST.format(**words))
        config = {
            f"{n0}_min": dice.randint(0, 5), f"{n0}_max": dice.randint(40, 90) * 100, f"{n1}_max": dice.randint(10, 80) * 50,
            f"blocked_{texts[0]}": [f"{texts[0]}-{dice.randint(200, 999)}" for _ in range(4)],
            f"rank_{n0}": dice.randint(1, 4), f"rank_{n1}": dice.randint(1, 9), "rank_flag": dice.randint(20, 90) * 100,
            **PACKAGE_EXTRAS.get(pkg, {}),
        }
        write(root, f"config/packages/{pkg}.json", json.dumps(config, indent=2) + "\n")
    write(root, "src/fernway/__init__.py", '"""Fernway: runs a small fulfilment depot, from order to doorstep."""\n')
    for name, text in SHARED.items():
        write(root, f"src/fernway/shared/{name}", text)
    write(root, "src/fernway/shared/topics.py", topics)
    right, wrong = ALLOCATION_RIGHT, ALLOCATION_WRONG
    body = wrong if has_bug else right
    write(root, "src/fernway/pricing/allocation.py", ALLOCATION + body)
    write(root, "src/fernway/billing/invoice.py", INVOICE.format(spread=body))
    write(root, "src/fernway/pricing/quote.py", QUOTE)
    write(root, "src/fernway/returns/refund.py", REFUND)
    write(root, "src/fernway/packing/slip.py", SLIP)
    write(root, "tests/money_flow_test.py", MONEY_TEST)
    write(root, "tests/flow_test.py", FLOW_TEST)
    write(root, "tests/__init__.py", "")
    write(root, "config/routes/base.json", json.dumps(BASE_ROUTES, indent=2) + "\n")
    for region, routes in REGION_ROUTES.items():
        write(root, f"config/routes/{region}.json", json.dumps(routes, indent=2) + "\n")
        write(root, f"config/regions/{region}.json", json.dumps(REGIONS[region], indent=2) + "\n")
    write(root, "docs/decisions/0007-rounding.md", ROUNDING)
    for name, title, why in DECISIONS:
        write(root, f"docs/decisions/{name}.md", f"# {int(name[:4])}. {title}\n\n{why}\n")
    write(root, "docs/changes.md", "# Changes\n\n- 41: worklists take a limit\n- 40: carriers can be recalled\n")
    write(root, "run_tests.py", RUN_TESTS)
    write(root, "build.py", BUILD)
    write(root, "README.md", "# Fernway\n\nRuns a small fulfilment depot, from order to doorstep. Python 3.9 or later, no "
          "dependencies.\n\n- `python3 run_tests.py [words]`: tests, with the full log\n- `python3 build.py`: checks and "
          "bundles every module\n- `src/fernway/<package>/README.md`: what each package does\n- `config/`: limits, regions "
          "and routes\n- `docs/decisions/`: why things are the way they are\n")


if __name__ == "__main__":
    main(Path(sys.argv[1]), "--bug" in sys.argv)
