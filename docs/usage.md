# Using Memorie

Everything the [README](../README.md) leaves out: installing, every command, what connecting changes, where data
is kept and how to see what you save.

## What it does

- **Remembers.** It indexes the project's text files and records prompts, replies, file edits, command results,
  errors and short notes such as decisions and failed attempts.
- **Reminds.** When you send a prompt, it gives the agent the files, notes and known errors that match. If
  nothing matches well enough, it adds nothing.
- **Comes by itself.** The agent gets what earlier chats said and did, and is told to call the memory only for what is missing. Chats are kept
  without a call; the agent saves only decisions and findings that neither the files nor the chat show.
- **Avoids repeats.** It warns an agent once before it creates a file that looks like another version of an existing one, or a
  document very similar to one.
- **Goes on after a compaction.** The chat or subagent gets back [what was asked and where the work stood](#after-a-compaction).
- **Shortens long output.** Long test, build and install output can be condensed. The original stays in the
  memory, with known secrets removed, and `memorie show <id>` prints it.
- **Starts a project.** A new one begins with [`MEMORIE.md`](#a-new-project).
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

New versions install themselves. Each time you open the app, before its window, and otherwise at most every three hours, Memorie asks its site for a new version, checks
its signature and installs it. Without a connection, or when the download is long, the window opens as it is and the update goes on behind it. [What it asks and checks](trust.md#network). [The releases](https://getmemorie.pages.dev/releases) list what is new.

| Command | What it does |
| --- | --- |
| `memorie update` | Check and install now |
| `memorie update --check` | Only say if there is a new version |
| `memorie update --off`, `--on` | Stop or allow updates by itself |

It needs an app in a folder you can write to, such as Applications. One opened from the disk image or from Downloads puts itself there and opens again. To update by hand, or from 0.1.5 or earlier, do one of these once:

- **With the install line:** run it again. It also renews the settings, skills and subagents of the agents you connected for every project.
- **With `Memorie.dmg`:** replace the app and open it once. It renews them.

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

`scripts/release.sh` makes and publishes a release in one step; `--dry-run` publishes nothing, and `--built` then publishes what it made. In it, `scripts/package-macos.sh` makes `dist/Memorie.dmg`, for Apple silicon and Intel. The app needs
macOS 14.5 or later.

The app is not signed with a developer identity. You can also run the window without a bundle:

```sh
cargo build -p cli -p app
target/debug/memorie-app
```

## Use it

Open Memorie and press **Connect** for Claude. That is once, for every project. In a terminal, the same is:

```sh
memorie install claude
```

It installs the MCP server, the skills and, for Claude Code and Codex, the hooks. Claude Code and Claude Desktop are set up together when both are on your computer; the
Code tab of Claude Desktop is Claude Code. Quit Claude Desktop and open it again so that its other chats see Memorie. Codex asks you to trust the
hooks. `memorie install` without a name covers every agent it finds, and `memorie uninstall claude` removes what was added.

You do not need the commands on this page to work: you can ask Claude for any of them in your own words.

### A new project

Open an empty folder in Claude and ask for what you want. In a folder that holds many things, such as Documents, Claude is told to make one for the project. Claude says in one line that it starts with `MEMORIE.md`, creates it, and goes on with your
request. If it writes another file first, Memorie creates the page. The project then appears in the window.

`MEMORIE.md` is one file at the top of the project:

- **About:** what the project is. Claude writes it, or it starts with the words of your README or manifest. Once written, Memorie does not change it.
- **A part between marks,** which Memorie keeps current: what the folders are for and how an agent carries on. It is rewritten only when
  that changes. Write your own words outside the marks.
- **Never in Memorie's part:** your chats, errors or paths in your home folder. Known kinds of secrets are removed. A name in the description of a folder is not.

It is a normal file of your project: if you commit it, whoever can read the repository can read it. It does not [share the map](#share-the-map-with-your-team).
A page that came with a cloned project stays as it came until an agent changes it here or you run `memorie page`.

**In a project that already has files,** the memory works without the page. Claude offers it and creates it if you say yes. A no is remembered. Memorie tells Claude to offer it three times at most, and stops when an answer names the page. Where the shell sandbox keeps `memorie page` from running, Claude writes the page with its own tool and Memorie keeps it the same way.

**What counts as a project:** a folder with Git or with a page of Memorie, one already in your list, or another folder where an agent creates or changes a file.
Your home folder, Desktop, Documents, Downloads, a folder that only holds other projects, and system and temporary folders do not become one by themselves; a folder inside
your Documents can. A question that changes no
file adds nothing, and a project you forgot stays forgotten.

### What happens by itself

| By itself | To turn it off |
| --- | --- |
| A new project gets `MEMORIE.md`, and an existing one an offer | `memorie page --off`; `--on` turns it back on. A page that is already there is still kept current; one you delete is not made again |
| Files and folders without a description show one from their own comments, headings and manifests, marked as automatic. What an agent or a person writes takes its place | No switch: it only reads the files that are already in the memory, and it is not part of a shared map. Those of folders do go into `MEMORIE.md` |
| Repeated or outdated notes are tidied and errors proven solved are closed, once a day at most and without an agent | `memorie keeper --off`; `--on` turns it back on, and `memorie keeper` shows the number to undo a run |
| Every few hours, and when you open the app, missing or old hooks, skills and settings of the agents you connected are put back. A hook or skill you edited stays as you left it, and a subagent you deleted stays out; a deleted hook, skill or server comes back | `memorie uninstall <agent>`; `memorie install claude --no-savings` for the subagents |
| New versions are installed | `memorie update --off` |

You decide whether to connect an agent, create the page in an existing project, [share or join a map](#share-the-map-with-your-team), forget a project, or let the
[Keeper](#keeper) use your Claude account.

### By hand

The window also shows a line to paste for each agent. **Manual** adds only the MCP server; Roo Code and Continue need it.
If the command is not found, copy the line from the window: it uses the full path when your PATH has no suitable folder.

| Command | What it does |
| --- | --- |
| `memorie install [agent]` | Install Memorie in an agent, or in all it finds, for every project |
| `memorie install claude --no-savings` | Only the memory, without the changes that aim to save tokens |
| `memorie install claude --window <n>` | Compact chats before `n` tokens. By default it depends on [how big yours are when they start](#is-it-worth-it) |
| `memorie install claude --savings` | Turn those changes back on after `--no-savings` |
| `memorie install claude --lean-main` | Also hide from the main session the connectors you have not used in 90 days; a subagent with every tool still has them. It limits the main session, so it is off unless you ask |
| `memorie usage` | Real token use of your chats, from their transcripts |
| `memorie usage --savings` | What Memorie saved you, less what it added, from real usage |
| `memorie usage --simulate` | Replay your chats and estimate what each change, or a window of your own, would do |
| `memorie page` | Create `MEMORIE.md` in a project that has none; `--no` says no for this project |
| `memorie page --off`, `--on` | Stop or allow creating and offering `MEMORIE.md` |
| `memorie prefix` | What every chat loads and you never use; `--plan`, `--apply` and `--undo` |
| `memorie gather` | Read many parts of the project in one call |
| `memorie install --repair` | Put back now what is missing or old in the agents you connected |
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

- **In the project's files:** a part of `MEMORIE.md` that says where the map is, and one line that points to it in `AGENTS.md` and `CLAUDE.md`, in those
  that exist. With neither, it creates `AGENTS.md`.
- **In the branch `memorie-map`:** the map as readable JSON, with purposes, links, flows and notes. Prompts, replies, command output
  and errors stay on your computer. In a public repository, your notes are public.
- **For the others:** with Memorie, their agent recommends the map once. On a yes it runs `memorie share --get`, which loads it, and from then on
  their notes on the project are sent too, if they can push. On a no it runs `memorie share --off` and does not ask again. Without Memorie, nothing changes: it is optional.
- **Afterwards:** updates travel both ways at the start of a chat and after the agent runs `git pull` or `git push`. If your remote
  does not take your changes, the map is only read.
- **To stop:** `memorie share --off`, on this computer. If you had joined, it also takes out what sharing added to `MEMORIE.md` and that line; commit that only if everyone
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

Context and condensed output were tried in real Claude Code chats. The similar-document warning has
not yet been seen working end to end in one. The Codex integration has only been tested with sample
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
database is not encrypted. Beside them are small files for Memorie itself:

| File | What it holds |
| --- | --- |
| `projects/<id>/page.json`, `tidied` | Whether the page was made here, offered or refused; when the last tidying was started |
| `projects/<id>/folder.json`, `share.json` | How to know the folder again; the state of a shared map |
| `chats/` | For a chat that made a project outside its open folder, the path of that project. No words of the chat |
| `installed.json`, `savings.json`, `agents.json` | What was installed in your agents, to repair or remove it |
| `ignored.json` | The projects you forgot |
| `page.off`, `keeper.off`, `update.off` | What you turned off |
| `update.checked` | When the last turn was |

The index respects `.gitignore` and skips hidden files, dependencies, build folders (except what Git tracks in them, up to 100 files a folder), binaries, files over 1 MB
and common names for secret files. Known kinds of secrets are removed before text is saved, but no filter catches
every secret.

A project folder that you rename or move on the same disk keeps its memory: it is found again with the next chat there, or with `memorie open`. A project deleted and cloned again at the same path keeps it too. When another project takes the path of one you moved, each gets its own. If nothing tells which of two folders a memory belongs to, both have it. If a database is damaged, Memorie sets it aside in the same folder and
starts a new one; it deletes nothing.

Long command outputs share 256 MB in each project: past that, the text of the oldest is emptied first. What you and the agent said is never shortened, and nothing else expires by itself. To erase a project's memory, disconnect its agents and use the bin button in the desktop
window, or close Memorie and delete its folder in `projects`. `memorie export` shows the project's id.

[When text leaves your computer](PRIVACY.md#when-text-leaves-your-computer).

## Keeper

The Keeper looks for duplicate, conflicting or outdated notes, duplicate documents and related errors. Once a day at most in each project, it applies by
itself what plain code is sure about and can undo.

```sh
memorie keeper                       # list what it found, and the last automatic run
memorie keeper --run                 # apply now what plain code is sure about
memorie keeper --off                 # not by itself; --on allows it again
memorie keeper --run --agent claude  # also ask your own Claude Code
memorie keeper --undo 1              # undo run 1
```

The run with `--agent claude` sends notes to Claude, uses your account and may cost money; Memorie sets a limit
of 0.10 USD for the run. That one never happens unless you ask for it. The Keeper does not edit your project's files or
rewrite the text of notes. The desktop window uses only the plain-code run.

## Is it worth it?

Your own numbers tell you: the app shows them on Home, and they are explained [below](#your-own-numbers). What our tests measured, good and
bad, with the method and its limits, is in [the results](evaluation.md).

`memorie install claude` makes two changes to spend less:

- **A light subagent, `memorie-light`,** with files, the shell, the web and project memory. Its first call takes about 9,650 tokens against
  26,800 for one with everything, in a large setup. `general-purpose` keeps every tool, skill, connector and MCP server. Claude chooses between them;
  if a light one lacks something, it says so and the step can go to the other.
- **Earlier compaction.** Claude Code compacts about 33,000 tokens below the window it is given. Without Memorie that is near 367,000 on models of a
  million tokens.

| Kind | Window |
| --- | --- |
| Chats that usually start with up to 85,000 tokens | 260,000 |
| Chats that usually start with up to 140,000 | 300,000 |
| Chats that start larger, or none to measure yet | Not set |
| `general-purpose` and `memorie-light` | 233,000 |

The usual start comes from your chats of the last 14 days. A window you set yourself stays. The windows were chosen by replaying real chats, so what
they save is an estimate.

`--no-savings` leaves both changes out, and `memorie uninstall claude` takes them back.

### After a compaction

In Claude Code, Memorie tells the summary what will come back, so that it holds only the rest. Then it adds, from the record of the chat:

- your first and latest messages, word for word unless they are very long; for a subagent, the task it was given;
- the files changed, with the lines not committed yet, and those read last;
- the last checks, the open tasks and what still runs in the background;
- the number that opens the whole saved state with `memorie show`.

### When a new chat is better

If a chat of 150,000 tokens or more has finished a long job and you ask for something that looks different, Memorie tells Claude that it may say, in one
sentence at the end, that a new chat would take fewer tokens. Once in each chat, and `--no-savings` turns it off.

### Your own numbers

Home shows, for all your projects and for each one, the tokens spent, the tokens saved and the percentage. They come from the usage that
Claude Code writes in your own chats, read on your computer, since the moment the savings were installed.

- **Spent** is every token Claude processed: new input, cache writes, cache reads and output, once for each call.
- **Saved** is what Memorie avoided, minus what it added. It is always shown as estimated, because what would have been sent without Memorie
  has to be worked out.
- **The percentage** is saved out of spent and saved together: 2M saved with 6M spent is 25%.

All tokens count alike, cached ones included. Most of them are cache reads, which cost a tenth of new input, or a twentieth on Opus and Sonnet 5.5 and 5.6, so a percentage of tokens is
not a percentage of the bill.

| Avoided | How it is worked out |
| --- | --- |
| Light subagents | The start an ordinary subagent would have had, less the light one's own, for every call. The ordinary start comes from your own runs, and is lowered when the chat that launched the subagent was itself small. Light ones are `memorie-light` and, up to 0.1.2, Memorie's `general-purpose` |
| Shortened output | What was left out of a long command output, for every call until the chat was compacted |
| Earlier compaction | For each chat that Claude Code compacted because of a window that Memorie set: what every later call would have sent until Claude Code compacted by itself, less what it sent. The call that wrote the summary, what was read again and the calls that only read again are taken off |

| Added, and taken off | How it is worked out |
| --- | --- |
| Memorie's own text and calls | All the text it put in your chats, for every call that carried it, at 2.2 characters per token, and the calls that only used Memorie |
| Work done twice | Agents with every tool that a light one had to start, and light runs that had to be done again |

A compaction counts only if Claude Code did it by itself, in a chat with a window of Memorie and at the size that window gives. One you asked
for, or one after a long wait, does not. Where Claude Code would have compacted comes from your other chats, or is 367,000 tokens, and is
earlier if you had set a window of your own. The summary call is not in the transcripts, so it is taken off the saving but is not in what was
spent.

New chats that carry on from an earlier one are not in these figures: what they would have read without Memorie cannot be proven. What Memorie
gave them is taken off as its own text.

Press the figure on Home to see from what the saving comes. If Memorie has not saved anything yet, the app says "No savings yet". Before there are chats to read,
it says that no tokens were measured.

`memorie usage --savings` shows the same figures with their parts, and also weighted by price. When the figure is low it tells why: which kinds
of chat spent the most, how large they began, how many began light, what Memorie does to new ones now, and how much subagents wrote again to
the cache after waiting over 5 minutes. `--json` has the same for a program. How a subscription counts cache reads is not
published, so there is a second reading for that.

`--simulate` replays your chats in tokens and in price. With no more options it tries each way of saving; with these it tries your own plan, where `agents` means every subagent:

| Option | What it tries |
| --- | --- |
| `--window W` | Compact with this window: one number for all, or by type, as in `main=260000,general-purpose=200000` |
| `--start S` | Begin with this many tokens, written the same way |
| `--back C` | Characters given to a chat after each compaction |
| `--again N` | Calls repeated after each compaction |
| `--by-start` | Show the chats by how large they start instead of by type |

It assumes the agent works the same way after a change, so treat it as an estimate.

## Not built yet

- File versions, compare and restore.
- Downloads for Linux and Windows.
- A fully native map. The window currently uses the system web view.
