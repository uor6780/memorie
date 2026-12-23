# Memory from the shell

Run these from inside the project, or add `--project <root>`.

| Command | Use |
| --- | --- |
| `memorie install <your-agent>` | Connect yourself in every project. Once per computer |
| `memorie join --agent <your-agent>` | Add this project by hand. Only if its map is not there, or the user had removed the project and wants it back |
| `memorie map` | The whole project at a glance. Run it first |
| `memorie map src/api` | One folder, file or flow in depth |
| `memorie search "refund webhook"` | Files, notes, chats and errors about a subject |
| `memorie show note:12` | Full text of a result |
| `memorie errors` | Open errors; run it before fixing a failure |
| `memorie learn` | Save a JSON batch from standard input |
| `memorie note` | Save one fact |
| `memorie guide build-map` | How to describe a project nobody has described |
| `memorie guide learn` | What is worth saving |

These match the MCP tools `memory_map`, `memory_search`, `memory_open`, `memory_errors`, `memory_learn`, `memory_note` and `memory_guide`. Where another guide names a tool, run its command.

## Save a batch

Quote the marker (`'JSON'`) so the shell does not change the text. Send the batch object itself, not wrapped in `batch`.

```sh
memorie learn <<'JSON'
{
  "folders": [{"path": "src/api", "purpose": "HTTP routes; no business rules here"}],
  "links": [{"from": "src/api/pay.ts", "to": "src/jobs/receipt.ts", "kind": "triggers", "why": "Queues the receipt after payment"}]
}
JSON
```

Add `--author <your-agent>` so the map shows who wrote it. The reply lists each rejected item with how to fix it. Fix and resend only those.

## Save one fact

```sh
memorie note --kind decision --author myagent --why "Two workers write at once" --file src/db.ts "Postgres instead of SQLite"
```

`--kind` is `decision`, `finding`, `failed_attempt` or `todo`. Put your own agent name in `--author`. Repeat `--file` and `--keyword` for several; use `--evidence` for the `file:line` or command that proves it.
