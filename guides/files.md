# Memory through files

For agents with no MCP tools and no shell. Everything is in `.memorie/` at the project root.

- `MAP.md`: the map of the project. Read it before any other file. It is rewritten by Memorie: do not edit it.
- `inbox/`: put what you learn here as new JSON files.

## Save what you learn

Create one new file per batch, with a name nobody else will use: `.memorie/inbox/<your-agent>-<date>-<time>.json`, for example `.memorie/inbox/myagent-20260301-1542.json`. Write it complete in one go.

```json
{
  "files": [
    {"path": "src/mail.py", "purpose": "Sends receipts; retries three times before giving up"}
  ],
  "links": [
    {"from": "config/mail.toml", "to": "src/mail.py", "kind": "configures", "why": "Sets the retry count"}
  ],
  "notes": [
    {"kind": "decision", "text": "Receipts are plain text", "why": "HTML mail was marked as spam", "files": ["src/mail.py"]}
  ]
}
```

- The file holds only the JSON object: no code fence, comments or trailing commas.
- Optional keys: `about` (what the project does), `folders`, `files`, `links`, `flows`, `notes`, `fixed` (errors you checked are gone, like `error:12`).
- A flow is `{"name": "Send a receipt", "steps": [{"path": "src/mail.py", "does": "Sends it"}], "why": "..."}`.
- Paths are relative to the project root and must exist. A `purpose` is cut at 160 characters, a `why` at 200.
- Link `kind`: `uses`, `tests`, `configures`, `documents`, `stores`, `triggers`, `related`.
- Note `kind`: `decision`, `finding`, `failed_attempt`, `todo`.
- A purpose says what the file is for, so an agent knows whether to open it. Leave out files you did not read: the order of steps goes in a flow, not in a purpose. `about` is a sentence saying what the project does, never its name or path.
- Say each fact once: in a purpose, a link or a note, not in all three.
- To correct something, send it again with the same path, link or flow name.

Rejected batches move to `inbox/rejected/` with a `.txt` that says how to fix them, and `MAP.md` lists them at the top.

Memorie reads the inbox while it is running, so `MAP.md` may not change at once. Do not wait for it or send the batch twice.

Save only what the next agent would otherwise have to rediscover. No guesses, secrets or personal data. Never commit `.memorie/`.
