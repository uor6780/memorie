# Build the map

You write what things mean. Memorie already knows sizes, imports and dates, and draws the picture. Never send positions, colours or sizes.

## Order

Do one step, send its batch, go on. A sent batch is kept even if you stop halfway.

1. **Gaps.** Call `memory_map` before listing or opening anything. Its missing section lists what matters most and nobody has described. Work from that list, top first, not from a file listing.
2. **Project and folders.** Read the README and the main manifest (`package.json`, `Cargo.toml`, `pyproject.toml`...). Describe the project (`about`) and each main folder. Skip generated, vendored and asset folders.
3. **Heaviest and most linked files.** Read only the first 60 lines and the exported names. Open more only if you still cannot say what the file is for. Take about 10 to 20 files. Take several at once with `memory_gather`, not one per turn. Include the settings files: say which behaviour each one controls. Leave out stubs and generated files.
4. **Links.** Send only links whose reason an import does not show: a config that switches behaviour, a table written here and read there, a test that guards a rule.
5. **Flows.** Send the 2 to 5 paths a user or a job really follows, from entry point to result. Start where the request, event or job really enters (the route, webhook or timer) and end where the user notices. Include failure paths that move money or data. When a step calls the next through an event, queue or setting, name it in `does`, and skip the shared plumbing that carries it.
6. **Decisions.** Send choices written in docs, comments or commits, with their reason. If the reason is not written anywhere, leave `why` out.

Do not open tests, lock files, fixtures or styles unless they are the point of the project.

## The batch

Argument `batch` of `memory_learn`. Every key is optional.

```json
{
  "about": "Web shop API: sells tickets and emails them as PDF",
  "folders": [
    {"path": "src/orders", "purpose": "Order lifecycle, from cart to refund"}
  ],
  "files": [
    {"path": "src/orders/checkout.ts", "purpose": "Reserves seats and charges the card; the only code that creates orders", "keywords": ["payment", "seats"]}
  ],
  "links": [
    {"from": "src/orders/checkout.ts", "to": "src/jobs/ticket.ts", "kind": "triggers", "why": "Queues the PDF ticket once the charge succeeds"}
  ],
  "flows": [
    {
      "name": "Buy a ticket",
      "steps": [
        {"path": "src/routes/buy.ts", "does": "Validates the cart"},
        {"path": "src/orders/checkout.ts", "does": "Charges and saves the order"},
        {"path": "src/jobs/ticket.ts", "does": "Emails the PDF"}
      ],
      "why": "The email is queued so a slow mail server cannot fail a payment"
    }
  ],
  "notes": [
    {"kind": "decision", "text": "Seats are held for 10 minutes in Redis", "why": "Database locks blocked other buyers", "files": ["src/orders/checkout.ts"]}
  ]
}
```

Limits and exact values:
- Paths: relative to the project root, with `/`, no leading `./`, no trailing `/`, copied exactly. The path must exist.
- `about` says in one sentence what the project does. `purpose` up to 160 characters. Every `why` up to 200.
- `keywords`: a list of words people would search for that are not in the path or the purpose.
- Link `kind`: `uses`, `tests`, `configures`, `documents`, `stores`, `triggers`, `related`. Prefer any other over `related`. `from` is the one that acts: the test `tests` the code, the config `configures` the server.
- Note `kind`: `decision`, `finding`, `failed_attempt`, `todo`. Optional: `why`, `files`, `evidence`, `keywords`.
- Send 5 to 30 items per batch. Sending the same item again updates it; it does not duplicate it.
- The reply lists each rejected item with how to fix it. The rest is saved: resend only the rejected ones.

## Good and bad

| | Bad | Good |
| --- | --- | --- |
| Purpose | "Auth utilities" (repeats the name) | "Signs and checks session cookies; every route goes through it" |
| Purpose | "Imports jwt and exports 3 functions" (lists code) | "Turns a login token into a user, or rejects it" |
| Folder | "Contains components" | "Screens of the checkout; each file is one step" |
| Link why | "a.ts uses b.ts" | "Reads the retry limit from here, so changing it slows checkout" |
| Flow | One step per function | One step per file, 3 to 7 steps, each saying what it achieves |
| Decision | "Uses Postgres" | "Postgres instead of SQLite", why: "Two workers write at once" |

Test for a purpose: would it tell an agent whether to open this file? If not, rewrite it.

## Stop when

- the project and every main folder have a purpose,
- the files at the top of the missing section are described,
- the main flows are sent.

Then call `memory_map` once and correct anything wrong. Leave small, obvious files undescribed: gaps there cost nothing.
