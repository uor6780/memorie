# What Memorie does on your computer

What the program writes, reads and runs, with the file that shows each point. Links go to the source in this repository, also at
[getmemorie.pages.dev/source](https://getmemorie.pages.dev/source).

Memorie is a memory for coding agents: a command, an MCP server that talks over standard input and output, a set of hooks and a
macOS window. It keeps one SQLite database per project on your computer. It has no server and no accounts.

**It changes how an agent works.** After `memorie install claude`, hooks run in every Git project, prompts and command output are
stored, and Claude Code's `general-purpose` subagent is replaced. The rest of this page is the detail.

## What each command writes

`~/.claude` moves with `CLAUDE_CONFIG_DIR`, and `~/.codex` with `CODEX_HOME`. The data folder is
`~/Library/Application Support/memorie` on macOS; `MEMORIE_HOME` moves it and the launcher.

| You run | It writes |
| --- | --- |
| [`install.sh`](../scripts/install.sh) | `Memorie.app` in `/Applications`, or in `~/Applications` when that is not writable. No agent settings, unless you add `--connect claude`. No `sudo` |
| Open the app | The launcher `~/.memorie/bin/memorie`; a `memorie` link in the first suitable folder of your `PATH` among `~/.local/bin`, `/opt/homebrew/bin`, `~/bin` and `~/.cargo/bin`; its own data |
| `memorie install claude` | The same launcher. The user-level server `memorie`, added by running `claude mcp add`. In `~/.claude/settings.json`: the hooks below, `autoCompactWindow`, `skillListingBudgetFraction` and `skillOverrides`. The skills `memorie` and `memorie-map` in `~/.claude/skills`. The subagent `~/.claude/agents/general-purpose.md`. A record of these changes in the data folder |
| `… --no-savings` | The same without the compaction, skill list, subagent and launch hook |
| `… --lean-main` | Also the agents `memorie-lean` and `memorie-full`, and the `agent` setting, when it finds connectors you do not use |
| `memorie install codex` | The server in `~/.codex/config.toml`, hooks in `~/.codex/hooks.json`, the two skills in `~/.agents/skills` |
| `memorie install <other>` | The server in that agent's own file and, for most, the two skills. [The files](agents.md) |
| `memorie join`, `memorie connect` | Agent settings inside the project and lines in `.git/info/exclude`; `join` also adds the project to the memory. `connect other` creates `.memorie/` |
| `memorie prefix --apply` | Claude Code settings, with a copy to go back with `--undo` |
| `memorie faults --to <file>` | A list of Memorie's own faults in the file you name. Off by default, and never sent |
| `memorie keeper --run` | Changes to notes in the database, reversible with `--undo` |

A setting you already have is kept: Memorie says so and leaves it. It stops if another server, skill or agent has its name.

## Hooks

In Claude Code, hooks run in the Git project where the agent works, or in a folder added by hand. They stay out of your home
folder itself, system folders and new projects in temporary folders.

| Event | What is read and stored |
| --- | --- |
| `SessionStart` | Refreshes the file index. Can add open errors and notes to the chat |
| `SubagentStart` | Refreshes the index and gives some subagents project facts |
| `UserPromptSubmit` | Stores your prompt. Can add matching files and notes |
| `PreToolUse` on edits | Reads the proposed change. Can add notes on the file |
| `PreToolUse` on `Agent`, `Task` and `Workflow` | Reads the task and the start of the transcript. Can change which subagent type starts, or the script of a workflow so that its agents start as the short type. It does not approve the call |
| `PostToolUse` on edits and `Bash` | Stores the change, or the command and its output. Can replace long output with a shorter text; the original stays in the database after redaction |
| `PostToolUseFailure` on `Bash` | Stores the command and its error |
| `PreCompact` | Reads the transcript and stores a summary of the chat's state. Can add instructions for the compaction |
| `Stop` | Stores the last reply |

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

## Network

The code opens no connections: it uses no socket and no HTTP client. The window loads its page from inside the program, blocks
other addresses and has a content policy that starts with `default-src 'none'`. There is no telemetry and no update check.

Three things around it do use the network:

- `install.sh` downloads the app.
- What Memorie adds to a chat reaches your agent's provider, like the rest of the chat.
- `memorie keeper --run --agent claude`, only when you type it, runs your own `claude` command with your notes. That goes to
  Anthropic and may cost money.

## Permissions

It runs as your user, without `sudo`, and is not sandboxed: it can read what you can. It starts other programs: `git`, `claude`, `id`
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

Look for network calls. The first command lists the system functions for connections that a program imports, and should print nothing.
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
| The subagent's full text | [general-purpose.md](../agents/general-purpose.md) |
| Launcher and `PATH` link | [join.rs](../crates/agent/src/join.rs), [path.rs](../crates/agent/src/path.rs) |
| Hook events, and the project's own settings | [connect.rs](../crates/agent/src/connect.rs) |
| What hooks store and answer | [hook.rs](../crates/agent/src/hook.rs), [handoff.rs](../crates/agent/src/handoff.rs), [launch.rs](../crates/agent/src/launch.rs) |
| Redaction patterns | [redact.rs](../crates/digest/src/redact.rs) |
| Data folder, private files, secret file names | [paths.rs](../crates/store/src/paths.rs) |
| Fault list off by default | [faults.rs](../crates/agent/src/faults.rs) |
| MCP tools | [tools.rs](../crates/mcp/src/tools.rs) |
| Window with no outside pages | [assets.rs](../crates/app/src/assets.rs), [main.rs](../crates/app/src/main.rs) |
| The one call to `claude` with your notes | [claude.rs](../crates/keeper/src/claude.rs) |
| Dependencies and licences | [Cargo.lock](../Cargo.lock), [THIRD_PARTY.md](THIRD_PARTY.md) |
| How the app is built | [bundle-macos.sh](../scripts/bundle-macos.sh), [package-macos.sh](../scripts/package-macos.sh) |
