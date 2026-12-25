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
connections itself, except to [ask for new versions](#update) through `curl`, and is not a proxy between the agent and its provider. Where you [share the map](#share-the-map-with-your-team),
it runs your own `git` to fetch and push it.

## Install

```sh
curl -fsSL https://getmemorie.pages.dev/install.sh | sh
```

The [script](../scripts/install.sh) checks the download's checksum and puts `Memorie.app` in `/Applications`, or in `~/Applications` when
that is not writable. It changes no agent settings. With `sh -s -- --connect claude` at the end it also runs `memorie install claude`.

You can use [Memorie.dmg](https://getmemorie.pages.dev/Memorie.dmg) instead: drag the app to Applications, open it, and allow it in System
Settings, Privacy & Security, Open Anyway. [What gets written and how to check it](trust.md).

## Update

From 0.1.6 new versions install themselves. Once a day at most, when a chat starts or the app is open, Memorie asks its site for a new version, checks
its signature and installs it. [What it asks and checks](trust.md#network). [The releases](https://getmemorie.pages.dev/releases) list what is new.

| Command | What it does |
| --- | --- |
| `memorie update` | Check and install now |
| `memorie update --check` | Only say if there is a new version |
| `memorie update --off`, `--on` | Stop or allow updates by itself |

It needs an app in a folder you can write to, such as Applications; one opened from the disk image does not update. To update by hand, or from 0.1.5 or earlier:

- **With the install line:** run it again. It also renews the settings, skills and subagents of the agents you connected for every project.
- **With `Memorie.dmg`:** replace the app, open it once, and run `memorie install claude`, or the agent you use, to renew them.
  Until you run it, a new Claude Code chat gets what was said and where the work stands, but not the files its first request needs.

If the window was open, press Restart in its notice, or quit it and open it again. From 0.1.3, a chat that is already open passes to the new version by itself; one started with
0.1.2 or earlier has to be restarted once.

Your memory and your own settings stay as they are. **Coming from 0.1.2 or earlier,** renewing Claude Code also takes out the `skillListingBudgetFraction` and
`skillOverrides` entries that Memorie wrote, so Claude sees again what each skill is for. It keeps yours.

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
open target/bundle.noindex/Memorie.app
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
| `memorie install claude --lean-main` | Also hide from the main session the connectors you have not used in 90 days; a subagent with every tool still has them. It limits the main session, so it is off unless you ask |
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
| `memorie help [command]` | List every command and option, or those of one |
| `memorie version` | Print the version |

Every command that works on a project accepts `--project <dir>`.

### Share the map with your team

Tell your agent: "Share this project's Memorie map in its repository." It runs `memorie share` and commits those
files with your work.

- **In the project's files:** only `MEMORIE.md` and one line that points to it in `AGENTS.md` and `CLAUDE.md`, in those
  that exist. With neither, it creates `AGENTS.md`.
- **In the branch `memorie-map`:** the map as readable JSON, with purposes, links, flows and notes. Prompts, replies, command output
  and errors stay on your computer. In a public repository, your notes are public.
- **For the others:** with Memorie, their agent recommends the map once. On a yes it runs `memorie share --get`, which loads it, and from then on
  their notes on the project are sent too, if they can push. On a no it runs `memorie share --off` and does not ask again. Without Memorie, nothing changes: it is optional.
- **Afterwards:** updates travel both ways at the start of a chat and after the agent runs `git pull` or `git push`. If your remote
  does not take your changes, the map is only read.
- **To stop:** `memorie share --off`, on this computer. If you had joined, it also removes `MEMORIE.md` and its line; commit that only if everyone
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

With an app downloaded in a browser that launcher is a copy of the command: after an update, agents keep the version they had
until you open the app, and `memorie status` says so. If you delete the app, the copy still works;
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

The index respects `.gitignore` and skips hidden files, dependencies, build folders (except what Git tracks in them, up to 100 files a folder), binaries, files over 1 MB
and common names for secret files. Known kinds of secrets are removed before text is saved, but no filter catches
every secret.

A project folder that you rename or move on the same disk keeps its memory: it is found again with the next chat there, or with `memorie open`. A project deleted and cloned again at the same path keeps it too. When another project takes the path of one you moved, each gets its own. If nothing tells which of two folders a memory belongs to, both have it. If a database is damaged, Memorie sets it aside in the same folder and
starts a new one; it deletes nothing.

Long command outputs share 256 MB in each project: past that, the text of the oldest is emptied first. What you and the agent said is never shortened, and nothing else expires by itself. To erase a project's memory, disconnect its agents and use the bin button in the desktop
window, or close Memorie and delete its folder in `projects`. `memorie export` shows the project's id.

[When text leaves your computer](PRIVACY.md#when-text-leaves-your-computer).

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

Your own numbers tell you: the app shows them on Home, and they are explained [below](#your-own-numbers). What our tests measured, good and
bad, with the method and its limits, is in [the results](evaluation.md).

`memorie install claude` makes two changes to spend less:

- **A light subagent, `memorie-light`,** with files, the shell, the web and project memory. Its first call takes about 9,650 tokens against
  26,800 for one with everything, in a large setup. `general-purpose` keeps every tool, skill, connector and MCP server. Claude chooses between them;
  if a light one lacks something, it says so and the step can go to the other.
- **Earlier compaction** of long subagents of both types, near 200,000 tokens, and of chats that start at up to 85,000 tokens. Larger chats are left as
  they are.

`--no-savings` leaves both out, and `memorie uninstall claude` takes them back.

### Your own numbers

Home shows, for all your projects and for each one, the tokens spent, the tokens saved and the percentage. They come from the usage that
Claude Code writes in your own chats, read on your computer, since the moment the savings were installed.

- **Spent** is every token Claude processed: new input, cache writes, cache reads and output, once for each call.
- **Saved** is what Memorie avoided, minus what it added. It is always shown as estimated, because what would have been sent without Memorie
  has to be worked out.
- **The percentage** is saved out of spent and saved together: 2M saved with 6M spent is 25%.

All tokens count alike, cached ones included. Most of them are cache reads, which cost about a tenth of new ones, so a percentage of tokens is
not a percentage of the bill.

| Avoided | How it is worked out |
| --- | --- |
| Light subagents | The start an ordinary subagent would have had, less the light one's own, for every call. The ordinary start comes from your own runs, and is lowered when the chat that launched the subagent was itself small. Light ones are `memorie-light` and, up to 0.1.2, Memorie's `general-purpose` |
| Shortened output | What was left out of a long command output, for every call until the chat was compacted |

| Added, and taken off | How it is worked out |
| --- | --- |
| Memorie's own text and calls | All the text it put in your chats, for every call that carried it, at 2.2 characters per token, and the calls that only used Memorie |
| Work done twice | Agents with every tool that a light one had to start, and light runs that had to be done again |

Earlier compaction is not in these figures. If Memorie has not saved anything yet, the app says "No savings yet". Before there are chats to read,
it says that no tokens were measured.

`memorie usage --savings` shows the same figures with their parts, and also weighted by price. How a subscription counts cache reads is not
published, so there is a second reading for that.

`--simulate` counts tokens only. It assumes the agent works the same way after a change, so treat it as an estimate.

## Not built yet

- File versions, compare and restore.
- Downloads for Linux and Windows.
- A fully native map. The window currently uses the system web view.
