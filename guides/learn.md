# Learn

Chats, the user's words and what files are for are kept without a call. Ask at the end of a task: did I decide or find something that neither the files nor the chat show, and would the next agent spend minutes finding it again? Save it only if yes.

| Save | How |
| --- | --- |
| A file or folder you now understand and the map lacks or has wrong | `folders` or `files` |
| A connection you found the hard way | `links`, with `why` |
| A path through several files | `flows` |
| A decision of the user, or a choice, and its reason | note `decision` |
| A surprising fact you confirmed | note `finding` |
| Something that did not work | note `failed_attempt`, with the reason in `why` |
| Work left undone | note `todo` |

Do not save: what you did this session, what the code plainly says, guesses (not even as a `todo` to check them), general programming advice, temporary state, secrets, personal data or pasted code.

## Send it

One `memory_learn` call with everything, in the same turn as your last check. A step of its own sends the whole chat again.

```json
{"batch": {
  "files": [{"path": "src/cache.py", "purpose": "Caches prices for 60 s; stale prices come from here"}],
  "notes": [{"kind": "failed_attempt", "text": "Lowering the cache time to 5 s does not fix stale prices", "why": "The CDN caches them too", "files": ["src/cache.py"]}]
}}
```

A batch note takes `kind`, `text` and optional `why`, `files`, `evidence` and `keywords`. For one fact alone, `memory_note` takes the same.

```json
{"kind": "finding", "text": "Tests need TZ=UTC", "why": "Date snapshots are stored in UTC", "files": ["tests/dates.test.ts"], "evidence": "TZ=UTC npm test"}
```

- `text`: one fact in one or two sentences that makes sense without this chat. No "the bug above".
- `files`: the files the fact depends on. A finding is marked as old when they change.
- `evidence`: the `file:line` you read or the command you ran. Without proof, leave it out.

## Update, do not duplicate

- Purposes, links and flows: send the same path, the same `from`, `to` and `kind`, or the same flow name. The new text replaces the old one.
- Rewrite someone else's text only if it is wrong, old or vaguer than yours, not to change its style.
- Notes: the same note sent twice is kept once, so no search is needed before saving. If your work proved it wrong, correct it even when it was not your task: save the true fact, starting with the id it replaces: "Replaces note:12: ...".

## Errors

Go down to the root cause, the change that stops the error from coming back.

1. Call `memory_errors` and skip anything listed as already failed.
2. When an attempt fails, save a `failed_attempt`: what you tried and why it could not work.
3. When fixed, run the same command again. If it passes, save a `finding`: the cause, the fix, and that command as `evidence`.

Bad: "Fixed the login test." Good: "Login test failed because the clock mock leaked from `billing.test.ts`; restore timers in `afterEach`."
