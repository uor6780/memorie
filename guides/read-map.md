# Read the map

`memory_map` gives the whole project, most important first. Sections with nothing to say are left out.

| You see | Use it to |
| --- | --- |
| What it is, how to run and check | Run those commands; do not search for others |
| Folders and key files with a purpose | Pick the 1 to 3 places your task touches |
| `a (does) -> b (does)` | Follow a flow from entry to result; start at the step that misbehaves |
| Decisions with a why | Keep them. If your task requires breaking one, tell the user |
| Open errors | Check whether your task is one of them before starting |
| `~` before a text | The file's own first words, not a description someone wrote |
| Missing | Nobody has described these: describe the ones you end up reading |
| May be old | The file changed after it was described: open it before trusting the text |

## Go deeper, cheapest first

1. `memory_map` with `{"target":"src/api"}` for a folder, `{"target":"src/api/pay.ts"}` for a file, or `{"target":"Buy a ticket"}` for a flow. Copy targets exactly from the map.
2. `memory_search` with `{"query":"refund webhook retry"}` when you know the subject but not the place.
3. `memory_open` with an id from a result, such as `{"id":"note:12"}`, for the full text.
4. `memory_gather` with the outlines, ranges, definitions and searches you still need, all in one call.
5. Open with your own read tool only the files you will change.

Stop as soon as you know which files to change. Do not zoom into every folder, and do not call `memory_map` again without a target unless you changed the map: it is already in your context.

A file missing from the map still exists; the map shows only the important ones. Search before concluding that something is not there.
