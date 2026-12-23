# Memorie

One memory per project, shared by all your coding agents. Free, local and written in Rust.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/hero-dark.webp">
  <img src="docs/images/readme/hero-light.webp" alt="Memorie draws a project as a map of folders, files and notes, with one note open: Trees block the signal." width="100%">
</picture>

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

[**Download Memorie for Mac**](https://getmemorie.pages.dev/Memorie.dmg), free, for macOS 14.5 or later. Drag it to
Applications and open it. Apple has not signed it, so macOS blocks the first opening: allow it in System Settings, Privacy &
Security, Open Anyway. You can also [build it from source](docs/usage.md#install-from-source).

Then connect your agent. This one line works for every project:

```sh
memorie install claude
```

Start a new chat in any Git project and it appears in Memorie. `memorie uninstall claude` takes everything back out.

## Fewer tokens

Subagents start much smaller with Memorie. In our largest test, six long subagents, the task cost **48% less**. All 54
tickets were solved, but one subagent also wrote in a file it was told not to touch. Everyday savings are smaller: we
estimate 21% to 25% over a real month, and only 6% to 10% over its last week. [Every result, good and bad](docs/evaluation.md).

## Good to know

- **Early version, 0.1.0.** It has only been run on macOS, and Claude Code is the only agent tried for real. The
  connections for Codex, Cursor, Gemini and others were tested with simulated clients.
- **Your data stays on your computer.** No accounts, no AI inside, no network calls. What Memorie gives an agent does
  reach that agent's provider, like the rest of the chat.
- **No licence yet**, so for now the code can be read but not reused.

[Every command and setting](docs/usage.md), [all agents](docs/agents.md), [how it is built](docs/architecture.md) and
[how to contribute](CONTRIBUTING.md).
