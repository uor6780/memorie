# How Memorie is built

Memorie is a Rust workspace. One memory has two faces: people see an animated 3D map in the desktop window, and
agents read the same data as compact text. Agents also write the meaning of the map: what files and folders are for,
how they connect and why, and flows. They never deal with coordinates or drawing.

Agents have three ways in, all on the same database:

1. **MCP:** `memorie mcp`, over standard input and output. One server serves every project: it uses the `project`
   argument of a call, else the current folder if it is a real project, else the roots the client reports. The tools
   offer `project` when nothing is resolved or the folder is not a Git repository. The first successful tool call
   adds the project to the list; starting the server does not.
2. **Command line:** `memorie map`, `learn`, `guide`, `search`, `note` and `errors`.
3. **Files:** `.memorie/` in the project, only after `memorie connect other`. Agents read `MAP.md` and leave JSON
   batches in `inbox/`. The permission is a mark next to the database, outside the project, so a cloned repository
   that brings its own `.memorie/` is ignored.

`memorie install <agent>` sets up one agent for the whole account: MCP server, skills and, for Claude Code and Codex,
hooks. On launch the app links `memorie` into the first suitable folder of the login shell's PATH; it never replaces
another file and never edits shell profiles. The first hook or tool call in a Git project adds and indexes it. Another folder is added when an agent
creates or changes a file in it, never for a question; [the rules](usage.md#a-new-project) leave out the home folder and the like. Later, what is missing or old in a connected
agent is put back, except hooks and skills the person edited, subagents they deleted, and agents they uninstalled.
A project the person forgets goes to `ignored.json` in the data folder: hooks stay silent and tool calls are
refused there until `memorie join`. If a project has its own hooks too, each event is handled once.

`memorie join` connects the agent that runs it to one project. The app, `install` and `join` keep a launcher at
`~/.memorie/bin/memorie`, or `bin/memorie` in `MEMORIE_HOME` when that is set (a symlink; a copy on Windows), and every setting uses that path, so the app can
move. An older version leaves the launcher of a newer one that works as it is. When macOS marked the app as a download, the launcher is a copy without that mark, written only while the app
the person allowed is running, and `memorie.origin` next to it says where it came from. The window watches `registry.json`, so a project that joins appears by itself. To check this in the real
web view, without showing a window, run `memorie-app --check --wait-join <seconds>` with an empty `MEMORIE_HOME` and join from another shell.

Claude Code and Codex also have hooks, which run `memorie hook <agent>` at fixed moments of a chat. The guides for
agents are in [`guides/`](../guides/) and are built into the program. [agents.md](agents.md) lists the agents.

## Crates

| Crate | Job |
| --- | --- |
| `store` | SQLite database, types, data folder and list of projects |
| `digest` | Removes secrets, condenses output, reads errors, decides which project and check they belong to |
| `index` | Scans project files, splits them into chunks and finds links between them |
| `atlas` | The agent face: writes the map as text, saves batches, holds the guides and the `.memorie/` folder |
| `watch` | Follows file changes in a project and updates the memory |
| `search` | Ranks results; builds the context for a prompt and the brief for a new chat; finds similar documents |
| `agent` | Answers hooks; connects and disconnects agents |
| `keeper` | Finds and tidies duplicate, conflicting or outdated notes |
| `gather` | Reads many parts of a project in one call, always as exact text |
| `meter` | Reads real token usage from local chats and replays them to estimate a change |
| `prefix` | Finds what every chat loads and never uses; turns it off and back on |
| `share` | Puts a project's map in its repository and keeps it in step, with the user's `git` |
| `update` | Asks the site for a new version, checks it and puts it in place of the installed app. The app starts it before its window, and later it, the hook of a new chat and the MCP server do. It also puts an app opened from a disk image in Applications |
| `mcp` | MCP server over standard input and output |
| `cli` | The `memorie` command |
| `app` | The `memorie-app` window, which embeds `ui/` |

Dependencies point one way: `store`, `digest`, `index`, `search`, `atlas` and `watch`, then `share`, then `agent`, `mcp` and
`keeper`, then `cli` and `app`. `mcp` also uses `keeper` to compare notes.

## Hooks

| Event | What Memorie does |
| --- | --- |
| `SessionStart` | Updates the index for a moment. New chat: a few lines on what Memorie is, and what the person said in earlier chats and where the work stands, in one text that fits a hook answer; without earlier chats, at most 600 characters of open errors, failed attempts, decisions and to-dos, or nothing. Resumed chat: only what other chats said since it was last used, or nothing. A few facts about the computer, only when true, such as the name Python has here |
| `PreCompact` (Claude Code) | Saves requests, rules, files, commands and open errors of the chat or subagent, and tells the summary to hold only what will not come back by itself |
| `SessionStart` after a compaction | For a chat or a subagent (`relay`): the words of who asked, the files changed with their lines, the last checks, what still runs, and the id of the whole saved state. Also the chat's own note, if it kept one. Without a transcript, only the note or that id |
| `UserPromptSubmit` | Saves the prompt. First prompt of a chat: what to do about [the project's page](#a-projects-page), older words of the person about it, and the files it needs, in parts from further commands. Later prompts: on a confident match, gives at most 500 characters of files, notes and errors. When a large chat turns to another job, once, that a new chat may be suggested. Notices the agent sends itself are ignored |
| `PreToolUse` | Before an edit, gives what is known about the file |
| `PostToolUse` | Records edits and command results, starts the project of a first file; condenses long output where the agent allows it |
| `PostToolUseFailure` (Claude Code) | Records the failure and adds known errors |
| `Stop` | Saves the reply, and from the transcript what no hook told, and updates the index. The turn is never given back |

Rules that every change must keep:

- A hook always exits with 0 and prints JSON. On an error or panic it prints `{}`. Release builds must therefore
  unwind on panic, not abort.
- Automatic lookups have a 45 ms limit, and what carries a new chat on has 250 ms; a late one is dropped. The goal for a whole hook is under 50 ms. This is
  not guaranteed: `Stop` may spend up to 150 ms on the index after the reply is finished.
- Text from memory is labelled as reference data, not instructions, and cannot close its own wrapper.
- An item is not given automatically twice to the same chat, unless the chat is cleared.
- Hooks only append context. They never change earlier messages.

### Limits of each agent

- **Claude Code** accepts a replacement for the output of a successful command. It ignores one for a failed
  command, so Memorie only adds context there.
- **Codex** sends output as plain text with no exit code. Its only way to replace output also tells the model that
  the command failed, so Memorie uses it only when the text already shows a failure.

## A project's page

`MEMORIE.md` has an About part, which belongs to the agent and the person, and a part between marks, which the program writes from the map and only when its content changes. In a
new project (no commits and no files of its own) the agent is told to create it with the first request; if a first file comes before it, the hook writes the page just after. `Stop` renews the kept part. In an
existing project the agent offers it: it is told to three times at most, until an answer of its names the page. An agent without hooks hears the same with its first question to the memory, and the MCP server writes and renews the page. The page never holds chats, errors or paths of a computer, and [sharing](usage.md#share-the-map-with-your-team) uses the same file.

## MCP tools

| Tool | Use |
| --- | --- |
| `memory_map` | The project at a glance, or one folder, file or flow in depth |
| `memory_learn` | Save a batch of purposes, links, flows and notes |
| `memory_search` | Search files, notes, chats and errors |
| `memory_gather` | Read ranges, outlines, definitions and searches of project files in one read-only call |
| `memory_open` | Read an item in full: `note:12`, `event:5` or `error:3` |
| `memory_note` | Save a short note |
| `memory_errors` | List known errors and failed attempts |
| `memory_guide` | Read a guide |
| `memory_fault` | Add a fault of Memorie itself to the list. Offered only when the person turned it on |

The server also sends short instructions when it starts and offers the prompt `build_map`.

## Data

Each project has one SQLite database in WAL mode, with an FTS5 index for search. The schema is in
[`crates/store/src/schema.sql`](../crates/store/src/schema.sql). The [user guide](usage.md#what-is-stored-and-where)
gives the folders.

| Tables | Contents |
| --- | --- |
| `files`, `links`, `chunks`, `chunks_fts` | The index of the project |
| `purposes`, `relations`, `flows` | What agents wrote about the project, with author and date |
| `found_purposes` | What files say about themselves in doc comments, headings and manifests, shown as automatic where nobody wrote a purpose. It is not shared |
| `gone`, `notices` | What was known about files that left, and the notices of file changes |
| `sessions`, `events` | Chats, with their prompts and replies, whole, and tool results. `Store::talks` and `Store::words` read what was said without touching the results |
| `notes`, `note_files` | Notes and the version of each file they refer to |
| `runs`, `errors`, `edits` | Checks, the errors they showed, and who edited what |
| `sent`, `gates` | What each chat already received |
| `usage` | Characters removed and added, for the estimate |
| `keeper_runs` | Keeper changes and how to undo them |

The schema is at version 3. Older databases are upgraded when opened, and an older program then refuses them, so
rebuild every installed copy together.

Text is passed through `digest::redact` before it is saved. Callers of `store` are responsible for this. What an agent
writes goes through `digest::clean`, which also drops invisible characters. Times are
Unix milliseconds, and paths are relative to the project with `/`.

A finding becomes stale when a file it refers to changes or disappears. Findings and to-dos also become stale when a name they quote (in
backticks, with an underscore, or as a call) is no longer anywhere in the project. Memorie takes back a mark it made when its cause goes:
every cited file is as it was, and the name is back. It never takes back a mark made by a person or the Keeper. Decisions and failed
attempts stay current, because applying the one and undoing the other is what removes those names; the Keeper lists those whose files are
gone.

A failed check is saved in the known project of the folder where it ran, which may not be the project of the chat, and so is the pass that
closes it. A check that ran in no known project adds no errors. An error closes when a pass covers what failed: the same check in the same
folder, or the whole suite that includes it. A pass of only some tests closes nothing outside them, and one whose result or folder is not
clear closes nothing. The error reopens if it comes back.

## Live files

`watch` runs while the desktop window or an MCP server is open. It updates the memory after about 120 ms without
changes. With neither running, the next index update catches up.

- A deleted file leaves every view, with its purpose, links, flows, errors and the notes tied only to it. They are
  archived, and return if the file does.
- A file moved inside the project with the same content keeps what was known about it.
- A missing or completely empty project folder changes nothing, because it may be a disk that is not mounted.
- The person gets one notice for changes made together. Its id in the page is `<project>:<number>`. Once clicked or
  on screen for 8 seconds, it never returns.

## Keeper

Without an agent, it applies only changes that plain code is sure about: it merges repeated notes, retires outdated ones and closes errors proven solved. `keeper::auto` does that once a day at most in each project; the `Stop` hook and the MCP server
start it as a separate process, `memorie keeper --auto`, which prints nothing. With `--agent claude`, it starts one
separate Claude Code process with no tools, hooks, MCP servers or saved session. It has a 90-second limit and a
0.10 USD budget. Plain code checks every proposal and discards those that are not allowed. The process has
`MEMORIE_KEEPER` set, so hooks ignore it.

## Desktop window

`app` opens a native window with tao and shows `ui/` in the system web view with wry. The page is embedded in the
binary, cannot load anything from the network, and sends the app a small fixed set of messages. The app follows
file changes and checks the database once a second while the page is visible. A project whose folder is gone stays in
the list with `missing: true`. The map is to be
ported to native Rust later, so product logic belongs in the crates.
