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

For macOS 14.5 or later, in a terminal:

```sh
curl -fsSL https://getmemorie.pages.dev/install.sh | sh
```

It checks the download's checksum, puts Memorie in Applications and changes no agent settings. macOS does not mark terminal
downloads, so the app opens without its warning. Then connect Claude Code, once for every project:

```sh
/Applications/Memorie.app/Contents/MacOS/memorie install claude
```

Start a new chat in any Git project and it appears in Memorie. `uninstall claude` in place of `install claude` takes the connection
back out. To do both steps at once, end the first line with `sh -s -- --connect claude`.

**Or with the disk image:** [download Memorie.dmg](https://getmemorie.pages.dev/Memorie.dmg), drag it to Applications and open it. Apple
has not signed it, so allow the first opening in System Settings, Privacy & Security, Open Anyway. You can also
[build it from source](docs/usage.md#install-from-source).

## Share the map with your team

Tell your agent:

> Share this project's Memorie map in its repository.

Teammates with Memorie load it, and everyone's updates travel through Git. It carries notes, never prompts or command output.
In a public repository, the notes are public. [How it works](docs/usage.md#share-the-map-with-your-team).

## Is it safe?

Connecting adds hooks that store your prompts and command output on your computer, and it changes Claude Code's settings. Nobody
independent has audited it yet. You can check it: [what it writes, and the code that proves it](docs/trust.md),
[privacy](docs/PRIVACY.md), [security](.github/SECURITY.md) and [dependencies](docs/THIRD_PARTY.md).

## Fewer tokens

Subagents start much smaller with Memorie. In our largest test, six long subagents, the task cost **48% less**. All 54
tickets were solved, but one subagent also wrote in a file it was told not to touch. Everyday savings are smaller: we
estimate 21% to 25% over a real month, and only 6% to 10% over its last week. [Every result, good and bad](docs/evaluation.md).

## Good to know

- **Early version.** It has only been run on macOS, and Claude Code is the only agent tried for real. The
  connections for Codex, Cursor, Gemini and others were tested with simulated clients.
- **Your data stays on your computer** unless you share a map or load a shared one. No accounts, no AI inside, and the program itself opens no
  connections; it runs your `git` to sync the maps you share. What Memorie gives an agent
  does reach that agent's provider, like the rest of the chat.
- **Open source** under the [Mozilla Public License 2.0](LICENSE).

[Every command and setting](docs/usage.md), [all agents](docs/agents.md), [how it is built](docs/architecture.md) and
[how to contribute](CONTRIBUTING.md).
