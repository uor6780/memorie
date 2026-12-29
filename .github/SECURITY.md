# Security

Please do not open a public issue for a security problem. Report it in private with
**Security > Report a vulnerability** in this repository. Say what you did, what happened and which version you used.

## Supported versions

Only the latest version gets fixes. Memorie [updates itself](../docs/usage.md#update) unless you turn that off.

## What to expect

Reports are read and answered in the same private thread. This is a small project, so there is no promised time for an answer or a
fix, and no reward program. Please agree on a date there before you publish the details.

## Scope

In scope: the `memorie` command, its hooks and MCP server, the macOS app, `install.sh`, the release files and the website. Problems in
an agent, its provider or a dependency belong to their own projects, unless Memorie makes them worse.

## What protects your memory

It stays on your computer, in a folder that only your user account can open. Known kinds of secrets are removed before saving, the program
connects only through `curl`, to ask for new versions, and `git`, for shared maps, and every download is checked. Nobody else, the makers of Memorie included, has a copy.

## Threat model

| Threat | What Memorie does | What remains |
| --- | --- | --- |
| Prompt injection through the memory. Notes, files and command output can hold text written to steer an agent | Gives it back marked as reference data, not instructions, and stops notes in hook text from closing that mark | An agent can still obey it. Treat the memory as untrusted data |
| A shared map written by someone else. Anyone who can push to the repository can change the branch `memorie-map` | Your agent joins only when you say yes. Checks and limits every entry, drops paths outside the project, and tells agents it is data | Its text can still carry a prompt injection, and it can change or remove entries in your memory. |
| Notes made public by sharing the map | Shares a project only when you ask for it or say yes to joining its map, and leaves out prompts, replies, command output and errors | Joining sends your notes on that project too, if you can push. In a public repository they are public, and copies remain after you stop |
| Secrets in the memory | Removes known kinds before saving and skips files that usually hold them | Unknown kinds get through, and the database is not encrypted |
| A malicious repository | Does not run the project's code. Refuses project settings that are links to places outside, turns off Git's `fsmonitor`, and ignores a `.memorie/` folder until you connect it | Its text is indexed and can reach an agent. `connect` approves the server name `memorie`, so review changes to a shared `.mcp.json` |
| Other users of the computer | Creates the databases for your user only | An administrator, or any program running as you, can read them |
| A replaced download | Publishes a SHA-256 and, for the files on GitHub from 0.1.1, build provenance from GitHub Actions | Updates by themselves also need the signature of the release key. There is no Apple Developer ID signature. The first install has only the checksum, which comes from the same site as the download |

[What Memorie writes and how to check it](../docs/trust.md), [privacy](../docs/PRIVACY.md) and
[dependencies](../docs/THIRD_PARTY.md).
