# Using Memorie

Everything the [README](../README.md) leaves out: installing, every command, what connecting changes, where data
is kept and how to see what you save.

## What it does

- **Remembers.** It indexes the project's text files and records prompts, replies, file edits, command results,
  errors and short notes such as decisions and failed attempts.
- **Reminds.** When you send a prompt, it gives the agent the files, notes and known errors that match. If
  nothing matches well enough, it adds nothing.
- **Asks to be used.** Its instructions tell the agent to check the memory in every task, look at what was already done before doing
  it again, and edit the file that exists. The agent decides.
- **Avoids repeats.** It warns an agent once before it creates a file that looks like another version of an existing one, or a
  document very similar to one. If a
  check fails or was skipped after an edit, it can send the agent back once per turn.
- **Shortens long output.** Long test, build and install output can be condensed. The original stays in the
  memory, with known secrets removed, and `memorie show <id>` prints it.
- **Shows it.** A desktop window draws each project as a map of its folders, files, links, notes and errors. What
  agents write about them appears there live.
- **Follows your files.** A deleted file leaves the memory within moments while Memorie is open or an agent is
  connected through MCP. If it comes back, so does what was known about it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/readme/follow-a-flow-dark.webp">
  <img src="images/readme/follow-a-flow-light.webp" alt="The Record a walk flow in Memorie: four files in order, what each one does, and the path between them on the map." width="100%">
</picture>

Search, matching and all automatic steps are plain code. Memorie contains no AI, opens no
connections itself and is not a proxy between the agent and its provider. Where you [share the map](#share-the-map-with-your-team),
it runs your own `git` to fetch and push it.

## Install

```sh
curl -fsSL https://getmemorie.pages.dev/install.sh | sh
```

The [script](../scripts/install.sh) checks the download's checksum and puts `Memorie.app` in `/Applications`, or in `~/Applications` when
that is not writable. It changes no agent settings. With `sh -s -- --connect claude` at the end it also runs `memorie install claude`.
Run it again to update, then open the app once.

You can use [Memorie.dmg](https://getmemorie.pages.dev/Memorie.dmg) instead: drag the app to Applications, open it, and allow it in System
Settings, Privacy & Security, Open Anyway. [What gets written and how to check it](trust.md).

## Install from source

You need Git and a current stable [Rust toolchain](https://rustup.rs) with support for the 2024 edition. In a
clone of this repository, run:

```sh
cargo install --locked --path crates/cli
```

This installs the `memorie` command in Cargo's `bin` folder, which must be on your `PATH`.

To build the macOS app, with the command inside it:

```sh
scripts/bundle-macos.sh
open target/Memorie.app
```

`scripts/package-macos.sh` makes the file for a release, `dist/Memorie.dmg`, for Apple silicon and Intel. The app needs
macOS 14.5 or later.

The app is not signed with a developer identity. You can also run the window without a bundle:

```sh
cargo build -p cli -p app
target/debug/memorie-app
```

## Use it

Open Memorie once. It adds the `memorie` command to a folder of your PATH. Then run this in a terminal, or paste
it into your agent:

```sh
memorie install claude
```

It installs the MCP server, the skills and, for Claude Code and Codex, the hooks, for every project. Start a new
chat in any Git project and it appears in Memorie. Codex asks you to trust the hooks. `memorie install` without a
name covers every agent it finds, and `memorie uninstall claude` removes what was added.

The window shows the line for each agent. **Manual** adds only the MCP server; Roo Code and Continue need it.
If the command is not found, copy the line from the window: it uses the full path when your PATH has no suitable folder.

| Command | What it does |
| --- | --- |
| `memorie install [agent]` | Install Memorie in an agent, or in all it finds, for every project |
| `memorie install claude --no-savings` | Only the memory, without the changes that aim to save tokens |
| `memorie install claude --window <n>` | Compact chats before `n` tokens. By default it depends on how big yours are when they start |
| `memorie install claude --savings` | Turn those changes back on after `--no-savings` |
| `memorie install claude --lean-main` | Also hide from the main session the connectors you have not used in 90 days; a subagent with every tool still has them |
| `memorie usage` | Real token use of your chats, from their transcripts |
| `memorie usage --savings` | What Memorie saved you, less what it added, from real usage |
| `memorie usage --simulate` | Replay your chats and estimate what each change would do |
| `memorie prefix` | What every chat loads and you never use; `--plan`, `--apply` and `--undo` |
| `memorie gather` | Read many parts of the project in one call |
| `memorie uninstall <agent>` | Remove what `install` added |
| `memorie join [--agent <name>]` | Connect the agent that runs it and add the project |
| `memorie agents` | List the agents Memorie knows and which are on this computer |
| `memorie map [target]` | Print the project as agents see it, or one folder, file or flow in depth |
| `memorie learn` | Save a JSON batch of purposes, links, flows and notes from standard input |
| `memorie guide [topic]` | Print the guides for agents |
| `memorie share` | Put the map in the project's repository; `--get` loads it, `--status` shows it, `--off` stops |
| `memorie search <words>` | Search files, notes, chats and errors |
| `memorie note <text> --kind decision --file <path>` | Save a note, optionally tied to a file |
| `memorie notes`, `memorie errors` | List current notes or open errors; add `--all` for the rest |
| `memorie show <id>` | Print the stored text of an event |
| `memorie export` | Print the project's stored state as JSON |
| `memorie help` | List every command and option |

Every command that works on a project accepts `--project <dir>`.

### Share the map with your team

Tell your agent: "Share this project's Memorie map in its repository." It runs `memorie share` and commits those
files with your work.

- **In the project's files:** only `MEMORIE.md` and one line that points to it in `AGENTS.md` and `CLAUDE.md`, in those
  that exist. With neither, it creates `AGENTS.md`.
- **In the branch `memorie-map`:** the map as readable JSON, with purposes, links, flows and notes. Prompts, replies, command output
  and errors stay on your computer. In a public repository, your notes are public.
- **For the others:** with Memorie, `memorie share --get` loads it; their agent is told to run it when it finds
  `MEMORIE.md`. From then on their notes are sent too, if they can push. Without Memorie, nothing changes: it is optional.
- **Afterwards:** updates travel both ways at the start of a chat and after the agent runs `git pull` or `git push`. If your remote
  does not take your changes, the map is only read.
- **To stop:** `memorie share --off`, on this computer. It also removes `MEMORIE.md` and its line; commit that only if everyone
  stops. The branch stays in the remote, and the command prints how to delete it.

A map written by others is untrusted data. [What that means](trust.md#sharing-the-map).

### Other agents

| Way in | For | How |
| --- | --- | --- |
| MCP | Cursor, Gemini, VS Code, Zed, OpenCode and others | `memorie connect <agent>` |
| Command line | Any agent that can run commands | Ask it to run `memorie guide` first |
| Files | Any agent that can read and write files | `memorie connect other` adds `.memorie/` to the project |

For Cline and Goose, `connect` prints what to paste. [All agents and their files](agents.md). Only Claude Code
has been tried as a real agent; the other connections were tested with simulated clients.

### What connecting changes

`connect` only edits files inside the project, keeps your other settings, and can be run again safely:

| Agent | Files |
| --- | --- |
| Claude Code | `.claude/settings.local.json`, `.mcp.json` |
| Codex | `.codex/hooks.json`, `.codex/config.toml` |

Files it creates are added to `.git/info/exclude`, because they contain a path on your computer. If Git already
tracks one of these files, Memorie writes just `memorie` there, so the command must be on the `PATH`. If you move
the app, open it once from its new place; the settings use the launcher
`~/.memorie/bin/memorie`, or `bin/memorie` inside `MEMORIE_HOME` when that is set.

With a downloaded app that launcher is a copy of the command. After you update the app, open it once: until then
agents keep the version they had, and `memorie status` says so. If you delete the app, the copy still works;
run `memorie uninstall <agent>` for each agent first if you want Memorie gone.

`uninstall` leaves the launcher, the `memorie` link in a folder of your `PATH` and your data. To remove them, quit Memorie,
delete that link if it points to the launcher, then delete `~/.memorie` and the [data folder](#what-is-stored-and-where).
Deleting the data folder erases every note. [The commands](trust.md#remove-everything).

For other agents it adds only the `memorie` server to the project file listed in [docs/agents.md](agents.md).

To remove the connection:

```sh
memorie disconnect claude
memorie disconnect codex
```

This removes only what Memorie added. The memory itself and the lines in `.git/info/exclude` stay.

## Differences between agents

| | Claude Code | Codex |
| --- | --- | --- |
| Context at the start, with each prompt and before edits | Yes | Yes |
| Condense long output that succeeded | Yes | No |
| Condense long output that failed | No; known errors are added as context | Yes, if the text clearly shows a failure |
| Reads success or failure from | The tool result | The text only, because Codex sends no exit code |
| Can help the Keeper | Yes | Not yet |

Context and condensed output were tried in real Claude Code chats. The similar-document warning and the check at the
end of a turn have not yet been seen working end to end in one. The Codex integration has only been tested with sample
hook messages, not yet in a real chat. No hook can remove earlier messages from a chat.

If something fails inside a hook, Memorie answers with nothing and the agent carries on.

## What is stored and where

| System | Folder |
| --- | --- |
| macOS | `~/Library/Application Support/memorie` |
| Linux | `$XDG_DATA_HOME/memorie`, or `~/.local/share/memorie` |
| Windows | `%LOCALAPPDATA%\memorie` |

Set `MEMORIE_HOME` to use another folder. On macOS and Linux, Memorie creates it for your user only
(mode 700), and closes one of yours that was left open to others the next time it writes there. It holds
`registry.json`, the list of projects, and one SQLite database per project in `projects/<id>/memory.db`. The
database is not encrypted.

The index respects `.gitignore` and skips hidden files, dependencies, build folders, binaries, files over 1 MB
and common names for secret files. Known kinds of secrets are removed before text is saved, but no filter catches
every secret.

Nothing expires by itself. To erase a project's memory, disconnect its agents and use the bin button in the desktop
window, or close Memorie and delete its folder in `projects`. `memorie export` shows the project's id.

Memorie sends your data nowhere, but the context it gives an agent becomes part of that chat and reaches the
agent's provider like the rest of it.

## Keeper

The Keeper looks for duplicate, conflicting or outdated notes, duplicate documents and related errors.

```sh
memorie keeper                       # list what it found
memorie keeper --run                 # apply only what plain code is sure about
memorie keeper --run --agent claude  # also ask your own Claude Code
memorie keeper --undo 1              # undo run 1
```

The run with `--agent claude` sends notes to Claude, uses your account and may cost money; Memorie sets a limit
of 0.10 USD for the run. It never happens unless you ask for it. The Keeper does not edit your project's files or
rewrite the text of notes. The desktop window uses only the plain-code run.

## Is it worth it?

**It depends on how much you use subagents.** In our largest test, six long subagents, the task cost 48% less with Memorie and
took 14% less time. All 54 tickets were solved, but one subagent also wrote in a file it was told not to touch, so that run failed
a check the plain one passed. Four other tasks cost 7% to 19% less and passed. Each case had one or two runs per side.
The instructions were changed after that mistake, but no run has checked the change. For daily use we estimate 21% to 25% less, from a
replay of a real 30-day history; its last week gives only 6% to 10%. Part of it, compacting long subagents, has not been tested live.
These runs came before the agent was told to use the memory in every task, and that change has not been measured.
[All results and limits](evaluation.md).

`memorie install claude` makes three changes to save. `--no-savings` leaves them out, and
`memorie uninstall claude` takes them back.

- **Lighter subagents.** Ordinary subagents start with files, the shell, the web, skills and the memory. One that needs a
  browser or a connector says so, and the step goes to an agent with every tool. In our tests they started at 16,000 to
  19,000 tokens, against 45,000 to 95,000 for ordinary ones. This is the size of the start, not the saving over a whole task.
- **A shorter skill list.** Every skill stays available.
- **Earlier compaction** of long subagents, near 200,000 tokens, and of chats that start under 85,000 tokens. Larger chats are left
  as they are.

### Your own numbers

`memorie usage --savings` reads the usage that Claude Code wrote in your own transcripts. The app shows the same net number.
Both sides count from the moment the savings were installed; what Memorie added before is shown apart.

- **What counts:** for each call of a light subagent, the start an ordinary one would have had, minus its own. The ordinary
  start comes from your own runs, and is lowered when the chat that launched the subagent was itself small.
- **What is taken off:** agents with every tool that a light one had to start, light runs that had to be done again, and all
  the text Memorie put in your chats, for every call that carried it. That text is measured in characters, at 2.2 per token,
  so this part is an estimate.
- **What is left out:** shortened output, compaction, the shorter skill list and projects in temporary folders.

Most of these tokens are cache reads, which cost about a tenth of new ones, so the command also gives the number weighted by
price. How a subscription counts cache reads is not published, so there is a second reading for that. Without enough runs it
says "not enough data", and if Memorie added more than it saved, the number is negative.

`--simulate` counts tokens only. It assumes the agent works the same way after a change, so treat it as an estimate.

## Not built yet

- File versions, compare and restore.
- Automatic updates, and downloads for Linux and Windows.
- A fully native map. The window currently uses the system web view.
