# What Memorie does on your computer

What the program writes, reads and runs, with the file that shows each point. Links go to the source in this repository, also at
[getmemorie.pages.dev/source](https://getmemorie.pages.dev/source).

Memorie is a memory for coding agents: a command, an MCP server that talks over standard input and output, a set of hooks and a
macOS window. It keeps one SQLite database per project on your computer. It has no server, no accounts and no telemetry: we keep nobody's data. A project's map leaves
your computer only if you share it through its repository, or [load one that is shared there](#sharing-the-map).

**It changes how an agent works.** After `memorie install claude`, hooks run in every Git project, prompts and command output are
stored, the agent is told to use the memory in every task, and Claude Code's `general-purpose` subagent is replaced by one with the same tools, with a light one beside it that Claude may choose. The rest of this page is the detail.

## What each command writes

`~/.claude` moves with `CLAUDE_CONFIG_DIR`, and `~/.codex` with `CODEX_HOME`. The data folder is
`~/Library/Application Support/memorie` on macOS; `MEMORIE_HOME` moves it and the launcher.

| You run | It writes |
| --- | --- |
| [`install.sh`](../scripts/install.sh) | `Memorie.app` in `/Applications`, or in `~/Applications` when that is not writable. No agent settings the first time, unless you add `--connect claude`. An update points the launcher to the new version and renews the settings of the agents you connected. No `sudo` |
| Open the app | The launcher `~/.memorie/bin/memorie`; a `memorie` link in the first suitable folder of your `PATH` among `~/.local/bin`, `/opt/homebrew/bin`, `~/bin` and `~/.cargo/bin`; its own data |
| `memorie install claude` | The same launcher. The user-level server `memorie`, added by running `claude mcp add`. In `~/.claude/settings.json`: the hooks below and, depending on how large your chats start, `autoCompactWindow`. It takes out the `skillListingBudgetFraction` and `skillOverrides` that versions up to 0.1.2 wrote, and only those. The skills `memorie`, `memorie-map` and `memorie-share` in `~/.claude/skills`. The subagents `general-purpose.md` and `memorie-light.md` in `~/.claude/agents`. A record of these changes in the data folder |
| `… --no-savings` | The same without the compaction and the subagents |
| `… --lean-main` | Also the agents `memorie-lean` and `memorie-full`, and the `agent` setting, when it finds connectors you do not use |
| `memorie install codex` | The server in `~/.codex/config.toml`, hooks in `~/.codex/hooks.json`, the three skills in `~/.agents/skills` |
| `memorie install <other>` | The server in that agent's own file and, for most, the three skills. [The files](agents.md) |
| `memorie join`, `memorie connect` | Agent settings inside the project and lines in `.git/info/exclude`; `join` also adds the project to the memory. `connect other` creates `.memorie/` |
| `memorie prefix --apply` | Claude Code settings, with a copy to go back with `--undo` |
| `memorie share` | In the project: `MEMORIE.md`, with the repository's address without credentials, and one line in `AGENTS.md` and `CLAUDE.md`, in those that exist; with neither, it creates `AGENTS.md`. In Git: the branch `memorie-map`, also pushed to the project's remote, and Memorie's own references under `refs/memorie`. In the data folder: `share.json`. [What it holds](#sharing-the-map) |
| `memorie share --get` | The shared map, into this computer's database, and the same references and `share.json`. It joins the updates |
| `memorie share --off` | Stops the updates on this computer, or says no to a map you never joined, which changes no file of the project. If you had joined, removes `MEMORIE.md` and its line from the project, and the references. The branch in the remote stays |
| `memorie faults --to <file>` | A list of Memorie's own faults in the file you name. Off by default, and never sent |
| `memorie update`, and the same by itself | The new `Memorie.app` in place of the old one, the launcher, and the settings of the agents you connected. In the data folder, `update.checked`, the time of the last check, and `update.off` if you turned it off |
| `memorie keeper --run` | Changes to notes in the database, reversible with `--undo` |

A setting you already have is kept: Memorie says so and leaves it. It stops if another server, skill or agent has its name.

## Hooks

In Claude Code, hooks run in the Git project where the agent works, or in a folder added by hand. They stay out of your home
folder itself, system folders and new projects in temporary folders.

In a project whose map is shared, hooks also bring and send map updates: at the start of a chat (at most once a minute),
and after the agent runs `git push`, `pull`, `fetch`, `merge` or `gh pr merge`. A separate Memorie process does it in the background.

| Event | What is read and stored |
| --- | --- |
| `SessionStart` | Refreshes the file index. Adds to a new chat what you said in earlier chats of the project, where the work stands, or open errors and notes. If one of the last three chats ended without a reply, reads the end of its transcript and stores what was missing |
| `SubagentStart` | Refreshes the index and gives some subagents project facts |
| `UserPromptSubmit` | Stores your whole prompt. Can add matching files and notes; with the first prompt of a chat, also older words of yours about it and the text of files it needs |
| `PreToolUse` on edits | Reads the proposed change. Can add notes on the file, or say that a file like the new one already exists |
| `PostToolUse` on edits, `Bash` and `memory_note` | Stores the change, or the command and its output. Can replace long output with a shorter text; the original stays in the database after redaction, within [256 MB for each project](usage.md#what-is-stored-and-where). Errors go to the known project where the command ran |
| `PostToolUseFailure` on `Bash` | Stores the command and its error |
| `PreCompact` | Reads the transcript and stores a summary of the chat's state. Can add instructions for the compaction |
| `Stop` | Stores the whole last reply. From the transcript of the turn, stores what you typed meanwhile, your answers to questions and the list of tasks |

Codex uses `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse` and `Stop`. If a hook fails, it answers with nothing and
the agent goes on. `memorie usage`, `memorie install claude` and the window also read Claude Code's transcripts, to count tokens and
see which tools you use.

## Redaction

Before text is saved, patterns replace known kinds of secrets with `[redacted]`: private keys, common provider keys, authorization
headers, passwords in URLs, and assignments such as `password=`. The index skips files that usually hold secrets, such as `.env` and
`*.pem`, and what `.gitignore` excludes.

**It misses things.** A password in a sentence, a key of an unknown kind or a short secret can be stored. Names, emails and other
personal data are not removed. The database is not encrypted.

## MCP tools

| Tool | Writes |
| --- | --- |
| `memory_learn`, `memory_note` | Purposes, links, flows and notes in the database |
| `memory_fault` | The fault list. Only offered when you turned it on |
| `memory_map`, `memory_search`, `memory_open`, `memory_gather`, `memory_errors`, `memory_guide` | No notes or project files. They can refresh Memorie's own index and counters |

No tool runs a shell command or edits your project's files.

## Sharing the map

It works project by project. `memorie share` puts the map in the project's own repository, as readable JSON in the
branch `memorie-map`.

- **It holds** what files and folders are for, links, flows and notes, each with its author label (such as the agent's name) and date.
  **It leaves out** prompts, replies, command output and errors, entries whose text has a path in your home folder, and files that Git ignores. Its commits
  carry the name "Memorie", not yours.
- **Whoever can read the repository can read it.** In a public repository your notes are public. Read them first with
  `memorie notes`: redaction does not remove names or other personal data.
- **After that it updates both ways**, without asking each time, until `memorie share --off`. The branch stays in the
  remote until someone deletes it, and copies stay with those who loaded it.
- **Ignoring a file later does not remove what was already shared about it.** To remove it:
  1. Add the file to `.gitignore` (Git must not track it), push that, and have the others who joined pull it.
  2. Run `git push origin --delete memorie-map`, and then `memorie share` on one computer. The new branch has no old history and nothing about
     ignored files.

  Someone who has not pulled that `.gitignore`, or who uses Memorie 0.1.2 or earlier, can send the old entries back. A note that also names a file
  that is not ignored is still shared with its whole text, so replace it first if that text is private. Everyone's own memory keeps what it had,
  hidden while the file is ignored. Clones, and the service that hosts the repository, may keep the old text.
- **You decide whether to join one.** In a repository with a `MEMORIE.md`, your agent is told to recommend it once, in one line, and to run
  `memorie share --get` only when you say yes or had already asked for it. **From then on your own purposes, links, flows and notes for
  that project are sent too**, if you can push there. A no runs `memorie share --off`: it changes no file and the map is not offered again.
- **A map from others is untrusted data.** Memorie takes at most 5 MB and 20,000 entries (when yours are more, the oldest stay only on your computer), shortens texts, drops paths outside the
  project and applies the redaction. When you join, what your memory already says about the same thing stays, only on your computer, until you change it. Later updates can still change or remove purposes, links, flows and notes in your memory, and its
  text reaches your agent, so prompt injection is still possible. Share only with people you trust.

## Network

**Updates.** Once a day at most, when a chat starts or the app is open, the installed app runs `/usr/bin/curl` to read `latest.json` and its signature
from `https://getmemorie.pages.dev`. The request says only `Memorie` as its user agent: nothing about you, your computer, your projects or the version you
have. Cloudflare, the web host, sees the connection and its address, like any web server. If there is a newer version, it downloads it, and
installs it only when all of this holds:

- `latest.json` has a valid Ed25519 signature of the key built into the program.
- The file has the size and the SHA-256 that `latest.json` says.
- The app inside is Memorie, of that same version, newer than yours; its signature seal is whole, and it runs on your computer.

The new app takes the place of the old one in one step, and if anything fails the old one stays. Then it points the launcher to the new
version and renews the settings of the agents you had connected, with the choices you made. `memorie update --off` turns this off and `--on` turns it back on.
A build of your own never updates itself.

The program itself opens no connections: it uses no socket and no HTTP client, and runs other programs for it. In projects where the map is shared, it runs your own
`git fetch` and `git push` for the branch `memorie-map`, and Git connects to the project's remote with your access. If the remote has no
such branch, `--get` reads the map from the address in `MEMORIE.md`, which must be plain `https` or a repository on
your computer, and sends nothing there.

The window loads its page from inside the program, blocks
other addresses and has a content policy that starts with `default-src 'none'`. There is no telemetry.

Three more things around it use the network:

- `install.sh` downloads the app the first time.
- What Memorie adds to a chat reaches your agent's provider, like the rest of the chat.
- `memorie keeper --run --agent claude`, only when you type it, runs your own `claude` command with your notes. That goes to
  Anthropic and may cost money.

## Permissions

It runs as your user, without `sudo`, and is not sandboxed: it can read what you can. It starts other programs: `curl`, `tar`, `codesign` and `plutil` for updates, `git` (which uses your Git access to
fetch and push a shared map), `claude`, `id`
for the greeting in the window, the clipboard tool, and your login shell once to read its `PATH`, which runs your shell's
start files. The data folder and the launcher's folder are for your user only (mode 700); if
yours was left open to others, Memorie closes it the next time it writes there. Databases are created with mode 600.

## Remove everything

1. `memorie uninstall claude`, and the same for each agent you connected. In projects you connected apart, `memorie disconnect claude`.
2. Quit Memorie and delete `Memorie.app`.
3. Delete the launcher, the link and the memory, which `uninstall` leaves in place. **The last line erases every note:**

```sh
ls -l "$(command -v memorie)"    # the link; delete it if it points to ~/.memorie/bin/memorie
rm -r ~/.memorie
rm -r ~/Library/Application\ Support/memorie
```

## Known limits

- It is not signed with an Apple Developer ID or notarized. Its ad hoc signature shows no author. macOS does not check a file that
  `curl` downloads in a terminal as it does one from a browser.
- Nobody independent has audited it.
- It is an early version, run only on macOS. Only Claude Code has been tried as a real agent.
- Notes and file text go back to agents as data, marked as not being instructions. That lowers the risk of prompt injection and does
  not remove it.
- A shared map comes from everyone who can push to that repository. Limits on its size and shape do not make its text safe.
- `memorie connect claude` approves the project server named `memorie` ahead of time. If `.mcp.json` is shared through Git, someone
  who can change it could change what that name runs.

## Check it yourself

Read the installer before running it:

```sh
curl -fsSL https://getmemorie.pages.dev/install.sh -o install.sh
less install.sh
```

Compare the checksum. It comes from the same site as the download, so it finds a damaged file, not a replaced site:

```sh
curl -fsSLO https://getmemorie.pages.dev/Memorie.tar.gz
curl -fsSLO https://getmemorie.pages.dev/Memorie.tar.gz.sha256
shasum -a 256 -c Memorie.tar.gz.sha256
```

Releases from 0.1.1 are built by GitHub Actions with build provenance, which ties the file to a commit and a workflow. Version 0.1.0
has none. `<repository>` is the owner and name that [the source link](https://getmemorie.pages.dev/source) opens:

```sh
gh attestation verify Memorie.tar.gz --repo <repository>
```

Look for network calls. The connections for a shared map belong to the `git` process, and those for updates to `curl`, so they do not show here.
The first command lists the system functions for connections that a program imports, and should print nothing.
The second lists open connections while Memorie runs:

```sh
nm -u /Applications/Memorie.app/Contents/MacOS/memorie* | grep -E '_(socket|connect|getaddrinfo|bind|listen)$'
lsof -nP -i -a -c memorie
```

The window uses the system's WebKit, which runs in processes of its own. `nettop` shows those too.

See what an install changes: copy `~/.claude/settings.json` before, and compare after with `diff`. Or
[build it from source](usage.md#install-from-source).

## Where each claim is proved

| Claim | File |
| --- | --- |
| Files written by `install`, and what `uninstall` removes | [install.rs](../crates/agent/src/install.rs), [savings.rs](../crates/agent/src/savings.rs), [helpers.rs](../crates/agent/src/helpers.rs) |
| The subagents' full text | [general-purpose.md](../agents/general-purpose.md), [memorie-light.md](../agents/memorie-light.md) |
| Launcher and `PATH` link | [join.rs](../crates/agent/src/join.rs), [path.rs](../crates/agent/src/path.rs) |
| Hook events, and the project's own settings | [connect.rs](../crates/agent/src/connect.rs) |
| What hooks store and answer | [hook.rs](../crates/agent/src/hook.rs), [handoff.rs](../crates/agent/src/handoff.rs) |
| What a shared map holds, its limits, and the `git` calls | [lib.rs](../crates/share/src/lib.rs), [map.rs](../crates/share/src/map.rs), [page.rs](../crates/share/src/page.rs), [git.rs](../crates/share/src/git.rs) |
| When the agent is told to recommend one, and to use the memory | [memorie-share](../skills/memorie-share/SKILL.md), [memorie](../skills/memorie/SKILL.md) |
| Redaction patterns | [redact.rs](../crates/digest/src/redact.rs) |
| Data folder, private files, secret file names | [paths.rs](../crates/store/src/paths.rs) |
| How updates are asked for, checked and installed | [lib.rs](../crates/update/src/lib.rs) |
| Fault list off by default | [faults.rs](../crates/agent/src/faults.rs) |
| MCP tools | [tools.rs](../crates/mcp/src/tools.rs) |
| Window with no outside pages | [assets.rs](../crates/app/src/assets.rs), [main.rs](../crates/app/src/main.rs) |
| The one call to `claude` with your notes | [claude.rs](../crates/keeper/src/claude.rs) |
| Dependencies and licences | [Cargo.lock](../Cargo.lock), [THIRD_PARTY.md](THIRD_PARTY.md) |
| How the app is built | [bundle-macos.sh](../scripts/bundle-macos.sh), [package-macos.sh](../scripts/package-macos.sh) |
