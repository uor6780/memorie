# Memorie

One memory per project, shared by all your coding agents. Free, local and written in Rust.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/hero-dark.webp">
  <img src="docs/images/readme/hero-light.webp" alt="Memorie draws a project as a map of folders, files and notes, with one note open: Trees block the signal." width="100%">
</picture>

<!-- result: written by design/readme/render.mjs -->
<a href="docs/evaluation.md">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/result-dark.webp">
  <img src="docs/images/readme/result-light.webp" alt="The same task drawn as two piles of sheets on one scale: 33.5M tokens without Memorie, 17.7M with Memorie. 47% fewer tokens, 15.8M saved." width="100%">
</picture>
</a>

**47% fewer tokens in our test:** 33.5M without Memorie, 17.7M with it, 15.8M saved, summed over every run.
Measured on 54 tickets shared by six subagents, 4 runs each way, with Claude Sonnet 5.5 and Claude Code 2.1.353. Checks passed: 284 of 284, without Memorie 284 of 284. All tokens count, cached ones included. Savings vary with use.
[How we measured](docs/evaluation.md).

<!-- /result -->

**Open a new chat and carry on.** It starts with what you said before, in your own words, where the work stands and the files it needs.
In our tests the new chat did the work right 12 times of 12. [Every run, and where it costs more](docs/evaluation.md#a-new-chat-on-a-project-in-progress).

## Your data is yours

**We keep nobody's data.** You run your own Memorie, on your own computer, and you control it. There is no account, no server and no
telemetry: nothing it stores is sent to us.

- **You control it.** Read, export or erase what it knows, and disconnect any agent, whenever you want.
- **It is always the newest version.** Each time you open it, and at most every three hours while you work, it asks our site for a new one, checks its signature and installs it. The request carries nothing
  about you or your projects; the web host sees the connection, like any web server. `memorie update --off` turns it off.
- **It is secured.** Known kinds of passwords and keys are removed before text is saved, only your user account can open the memory's folder, and
  the installer checks every download before using it.

Text leaves your computer in two cases: what Memorie gives your agent goes to that agent's provider with the rest of the chat, and
a project map that you share, or join, goes to that project's Git repository.

[Privacy](docs/PRIVACY.md), [security](.github/SECURITY.md), and [every file it writes, with the code that proves it](docs/trust.md).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/shared-memory-dark.webp">
  <img src="docs/images/readme/shared-memory-light.webp" alt="Two Memorie cards over the project map: what one agent noted on merge.ts, and a related note updated by another agent." width="100%">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/inside-a-file-dark.webp">
  <img src="docs/images/readme/inside-a-file-light.webp" alt="The engine.ts card in Memorie: what the file does, its changes, its size, two errors and the last note, beside the files it connects to." width="100%">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/every-project-dark.webp">
  <img src="docs/images/readme/every-project-light.webp" alt="The Memorie home screen with six sample projects, each drawn as its own small map." width="100%">
</picture>

## Start

For macOS 14.5 or later. No terminal needed:

1. [Download Memorie.dmg](https://getmemorie.pages.dev/Memorie.dmg), drag it to Applications and open it. Apple has not signed it, so allow the
   first opening in System Settings, Privacy & Security, Open Anyway.
2. Press **Connect** for Claude in Memorie's window, once for every project. If Claude Desktop is open, quit it and open it again.
3. Start a new chat in the Code tab of Claude Desktop, or in Claude Code.

**Or in a terminal,** without that warning. This line does steps 1 and 2:

```sh
curl -fsSL https://getmemorie.pages.dev/install.sh | sh -s -- --connect claude
```

It checks the download's checksum. Leave out ` -s -- --connect claude` to install without connecting anything. You can also
[build it from source](docs/usage.md#install-from-source).

## From then on

- **In a new project,** Claude starts by creating `MEMORIE.md`, a page that says what the project is and how any agent carries it on. The project
  appears in Memorie by itself.
- **In a project you already have,** the memory works without the page. Claude offers it, and a no is remembered.
- **By itself,** Memorie records the work, describes files from their own first words, tidies repeated notes once a day at most, and repairs and updates
  itself.
- **Still yours to decide:** sharing a map, erasing a project, and anything that costs money.

[What is in the page, and how to turn each thing off](docs/usage.md#what-happens-by-itself).

## Share the map with your team

Tell your agent:

> Share this project's Memorie map in its repository.

Teammates with Memorie are asked if they want to join it, and everyone's updates travel through Git. It carries what files are for, links, flows and notes, never prompts or command output.
In a public repository, the notes are public. [How it works](docs/usage.md#share-the-map-with-your-team).

## Fewer tokens

Claude keeps every tool, skill and connector, and so do its general subagents. Memorie adds three ways to spend less:

- **A light subagent, `memorie-light`,** for work that needs only files, the shell, the web and the memory. Its first call is about 9,650
  tokens against 26,800 in a large setup. Claude chooses when to use it.
- **Earlier compaction** of long chats and subagents. What was asked, the files changed and the last checks come back after it. In a large chat that
  turns to another job, Claude may suggest a new one, once.
- **Shorter command output,** with the original kept in the memory.

What you save depends on your work. The app shows your own tokens spent and saved, [counted from your chats](docs/usage.md#your-own-numbers), and
[every test, good and bad](docs/evaluation.md) is published.

## Good to know

- **Early version.** It has only been run on macOS, and Claude Code is the only agent tried for real. The
  connections for Codex, Cursor, Gemini and others were tested with simulated clients.
- **No AI inside.** Search and every automatic step are plain code.
- **Open source** under the [Mozilla Public License 2.0](LICENSE).

[Every command and setting](docs/usage.md), [all agents](docs/agents.md), [how it is built](docs/architecture.md) and
[how to contribute](CONTRIBUTING.md). [Dependencies](docs/THIRD_PARTY.md) and their licences.
