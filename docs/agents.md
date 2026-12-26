# Connecting an agent

There are three ways in. Use the first one your agent supports.

| Way | For | What it uses |
| --- | --- | --- |
| MCP | Agents that can start a local MCP server | `memorie mcp` |
| Command line | Any agent that can run commands | `memorie map`, `memorie learn`, `memorie guide`, `memorie search` |
| Files | Agents that can only read and write project files | The `.memorie/` folder |

For Claude, press **Connect** in the window. For any agent, `memorie install <agent>` does it, in a terminal or pasted into the agent. It merges the MCP server
into the agent's account settings, adds the skills `memorie`, `memorie-map` and `memorie-share` if the agent has a skills folder and,
for Claude Code and Codex, the hooks. It refuses files it cannot read safely. Roo Code and Continue are set up by
hand: choose Manual in the window. `memorie join --agent <name>` connects one project only.

All three use the same memory. What one agent saves, the next one can read.

## MCP

Most agents accept this entry:

```json
{
  "mcpServers": {
    "memorie": {
      "command": "memorie",
      "args": ["mcp"]
    }
  }
}
```

If the agent cannot find `memorie`, use the full path of the program. Paths belong to your computer, so keep the
file out of Git. Add the entry to the file if it already exists; do not replace its other contents.

### In the project

| Agent | File | Shape | Before it runs |
| --- | --- | --- | --- |
| Claude Code | `.mcp.json` | Above | Approve the server |
| Codex | `.codex/config.toml` | [Codex](#codex) | Trust the project |
| Cursor | `.cursor/mcp.json` | Above, plus `"type": "stdio"` | Tool calls ask first |
| VS Code Copilot | `.mcp.json` | Above, plus `"type": "stdio"` | May ask you to trust the server |
| Copilot CLI | `.mcp.json` or `.github/mcp.json` (Memorie uses the second) | Above, plus `"type": "local"` and `"tools": ["*"]` | Trust the folder |
| Gemini CLI | `.gemini/settings.json` | Above | Trust the folder |
| OpenCode | `opencode.json` | [OpenCode and Kilo Code](#opencode-and-kilo-code) | Nothing documented |
| Zed | `.zed/settings.json` | [Zed](#zed) | Trust the worktree |
| Windsurf, now Devin Desktop | `.devin/mcp_config.json` | Above | Tool calls ask first |
| Roo Code | `.roo/mcp.json` | Above | Tool calls ask first |
| Kilo Code | `kilo.json` or `.kilo/kilo.json` | [OpenCode and Kilo Code](#opencode-and-kilo-code) | Follows your tool permissions |
| Junie | `.junie/mcp/mcp.json` | Above | May need approval in `/mcp` |
| Amp | `.amp/settings.json` | [Amp](#amp) | `amp mcp approve memorie` |
| Qwen Code | `.qwen/settings.json` | Above | Trust the folder; may need `qwen mcp approve memorie` |
| Kiro | `.kiro/settings/mcp.json` | Above | Tool calls ask first |
| Continue | `.continue/mcpServers/memorie.yaml` | [Continue](#continue) | Use agent mode |
| Warp | `.warp/.mcp.json` | Above | Turn the server on in each session |
| Factory Droid | `.factory/mcp.json` | Above, plus `"type": "stdio"` | Tool calls ask first |
| Antigravity | `.agents/mcp_config.json` | Above | Trust the workspace |

Older VS Code setups use `.vscode/mcp.json` with `servers` instead of `mcpServers`. VS Code now marks that format as
deprecated.

### Only for your whole user account

The documentation of these agents describes no project file for MCP servers. Use the entry without
`--project`: the server finds the project of each chat, or asks the agent to name it.

| Agent | File |
| --- | --- |
| Cline CLI | `~/.cline/data/settings/cline_mcp_settings.json` |
| Cline in an editor | Open it from MCP Servers, Configure, Configure MCP Servers |
| Goose | `~/.config/goose/config.yaml`; on Windows, `%APPDATA%\Block\goose\config\config.yaml` |

### Skills

`memorie install` writes `memorie/SKILL.md`, `memorie-map/SKILL.md` and `memorie-share/SKILL.md` in the agent's account folder.

| Agent | Folder |
| --- | --- |
| Claude Code | `~/.claude/skills`, or `skills` in `CLAUDE_CONFIG_DIR` |
| VS Code Copilot | `~/.copilot/skills` |
| Cline | `~/.cline/skills` |
| Antigravity | `~/.gemini/config/skills` (not confirmed in its own documentation) |
| Codex, Cursor, Copilot CLI, Gemini CLI, OpenCode, Zed, Windsurf, Kilo Code, Junie, Goose, Qwen Code, Kiro, Warp, Factory Droid | `~/.agents/skills`, removed with the last agent that uses it |
| Amp, Roo Code, Continue | None |

### Other shapes

#### Codex

```toml
[mcp_servers.memorie]
command = "memorie"
args = ["mcp"]
```

#### OpenCode and Kilo Code

```json
{
  "mcp": {
    "memorie": {
      "type": "local",
      "command": ["memorie", "mcp"],
      "enabled": true
    }
  }
}
```

OpenCode 2 has a newer shape, with servers under `mcp.servers`, and still accepts this one.

#### Zed

```json
{
  "context_servers": {
    "memorie": {
      "command": "memorie",
      "args": ["mcp"]
    }
  }
}
```

#### Amp

```json
{
  "amp.mcpServers": {
    "memorie": {
      "command": "memorie",
      "args": ["mcp"]
    }
  }
}
```

#### Continue

```yaml
name: Memorie
version: 0.0.1
schema: v1
mcpServers:
  - name: memorie
    type: stdio
    command: memorie
    args: ["mcp", "--project", "/absolute/path/to/project"]
```

#### Goose

```yaml
extensions:
  memorie:
    type: stdio
    name: memorie
    enabled: true
    cmd: memorie
    args: ["mcp", "--project", "/absolute/path/to/project"]
    envs: {}
    timeout: 300
```

## Command line

An agent with a shell needs no setup beyond the `memorie` program. Tell it: "Run `memorie guide`, then `memorie map`."
To make that permanent, put the sentence in the instruction file your agent reads. `AGENTS.md` works for most.
Exceptions:

- **Claude Code** reads `CLAUDE.md`, and by default reads `AGENTS.md` only if there is no `CLAUDE.md`.
- **Gemini CLI** reads `GEMINI.md` unless you change `context.fileName`.
- **Continue** documents `.continue/rules/`, not `AGENTS.md`.
- **Zed** uses only the first file it finds: `.rules`, `.cursorrules`, `.windsurfrules`, `.clinerules`,
  `.github/copilot-instructions.md`, `AGENT.md`, `AGENTS.md`, `CLAUDE.md`, `GEMINI.md`.

## Files

For an agent with neither MCP nor a shell, connect it as "any other agent". Memorie then keeps a `.memorie/` folder in
the project. The agent reads `README.md` and `MAP.md`, and leaves what it learned as JSON in `inbox/`. Memorie must be
running to collect it. The folder is excluded from Git on your computer.

The command is `memorie connect other`. Until you run it, Memorie ignores a `.memorie/` folder, including one that came
with a cloned project, and it refuses to connect while that folder's inbox already has files. Disconnecting saves what
is left in the inbox, then removes the folder.

## Limits

- **Claude Desktop has two kinds of chat.** Its Code tab is Claude Code, so `memorie install claude` covers it, hooks
  included. Its other chats have no hooks: they get the memory's tools, and Claude decides when to use them. Connecting either sets up both when both are on
  the computer, and `memorie uninstall claude-desktop` takes those chats out.
- **Web chats cannot read this memory by themselves.** claude.ai and chatgpt.com run on remote servers and cannot start
  a program on your computer. Their connectors need a server they can reach remotely, and Memorie does not offer one.
  You can paste or upload `MAP.md`, but that copy will not update, and it sends the content to that service.
- **Any agent can read `MEMORIE.md`,** the [page in the project](usage.md#a-new-project), with no connection. It says what the project is and how to carry on, not what was said.
- **Cloud agents have the same limit.** An agent working on a copy of the repository in the cloud does not see the
  memory on your computer. If the project [shares its map](usage.md#share-the-map-with-your-team), it can read that copy in the
  branch `memorie-map`.
- **You may have to approve the server.** Memorie does not approve itself.
- **Connected does not mean used.** Claude Code and Codex have hooks, which bring earlier work by themselves. The others are told what the memory
  tools are for, and decide when to call them.
- **What an agent reads reaches its provider**, like the rest of the chat.
- **Not every agent has been tried.** The files and shapes above come from each product's official documentation, checked
  on 22 December 2026. They have not all been tested with Memorie, and products change them.

## Sources

[Claude Code](https://code.claude.com/docs/en/mcp),
[Codex](https://learn.chatgpt.com/docs/extend/mcp?surface=cli),
[Cursor](https://cursor.com/docs/context/mcp),
[VS Code](https://code.visualstudio.com/docs/agents/reference/mcp-configuration),
[Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers),
[Gemini CLI](https://github.com/google-gemini/gemini-cli/blob/main/docs/tools/mcp-server.md),
[OpenCode](https://opencode.ai/docs/migrate-v1/),
[Zed servers](https://zed.dev/docs/ai/mcp) and [trust](https://zed.dev/docs/worktree-trust),
[Devin Desktop](https://docs.devin.ai/desktop/cascade/mcp),
[Cline](https://docs.cline.bot/mcp/configuring-mcp-servers),
[Roo Code](https://roocodeinc.github.io/Roo-Code/features/mcp/using-mcp-in-roo),
[Kilo Code](https://kilo.ai/docs/automate/mcp/using-in-kilo-code),
[Junie](https://junie.jetbrains.com/docs/junie-cli-mcp-configuration.html),
[Amp](https://ampcode.com/docs/customize/mcp),
[Goose](https://goose-docs.ai/docs/guides/config-files),
[Qwen Code](https://qwenlm.github.io/qwen-code-docs/en/users/features/mcp/),
[Kiro](https://kiro.dev/docs/mcp/configuration/),
[Continue](https://docs.continue.dev/customize/deep-dives/mcp),
[Warp](https://docs.warp.dev/agent-platform/capabilities/mcp),
[Factory Droid](https://docs.factory.com/cli/configuration/mcp),
[Antigravity](https://antigravity.google/docs/mcp),
[claude.ai connectors](https://support.claude.com/en/articles/11175166-get-started-with-custom-connectors-using-remote-mcp).
