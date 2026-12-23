# Contributing to Memorie

Thanks for helping. Memorie gives each project one local memory shared by all coding agents. An early version runs
from source. The most useful contributions right now are:

- Reports from real use, above all with Codex and on Linux or Windows, which have had little or no testing.
- Prompts for which Memorie gave the wrong context, or none when it should have.
- Repeatable comparisons of the same task with and without Memorie. See the
  [results so far](docs/evaluation.md).

## Before you start

- For a small fix, open a pull request directly.
- For a feature or a large change, open an issue first so we can agree on the approach before you spend time
  on it.

## What fits the project

- Everything is stored on the user's computer, and Memorie needs no account.
- Nothing depends on a paid service of ours or anyone else's, beyond the coding agent the user already has.
- There is no AI inside the product. Search and automatic steps are plain code. Only the Keeper may call the
  user's own agent, and only when the user asks for that run.
- Memorie connects to agents through hooks, MCP and files. It is not an API proxy.
- Savings are shown as estimates, including when they are negative. Don't claim a saving without a test that
  others can repeat.
- Do not contribute code or assets taken from a closed-source app, or obtained by decompiling one. Public
  documentation and public discussions are fine as references.

## Build and test

You need a current stable Rust toolchain. [How Memorie is built](docs/architecture.md) explains the crates and the
rules that hooks must keep.

```sh
cargo build --workspace
cargo test --workspace
cargo test -p search        # one crate
cargo clippy --workspace --all-targets
node ui/test/run.mjs        # interface test
cargo build -p cli -p app && cargo build -p app --example page
node ui/test/live.mjs       # the page with real data and three agents writing
```

The interface test needs Node.js and a headless browser: `npx playwright install chromium-headless-shell`. Set
`CHROME` to use another one.

Use a temporary data folder and a throwaway project when you try things by hand, so that you don't touch your own
memory:

```sh
export MEMORIE_HOME="$(mktemp -d)"
target/debug/memorie open <folder>
target/debug/memorie-app --check <folder>
```

`memorie-app --check` loads the page in the system web view without showing a window, reports whether it loaded
without errors, and closes. `--check --tour <folder>...` also walks through every screen.

`cargo test` alone covers only the command line, because it is the default package. The speed tests are ignored
by default: run them with `cargo test --release -p index -p search -- --ignored --nocapture`.

## Pull requests

- Keep each pull request to one change, and explain the problem it solves.
- Add or update tests when you change behaviour, and say how you tested it.
- Include a screenshot when you change the interface.
- Write code, comments, commits and interface text in English.
- Never include personal data, secrets or real chats and memory in code, tests or screenshots.
