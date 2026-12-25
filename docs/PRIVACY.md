# Privacy

Memorie has no accounts, no server and no telemetry. Its makers receive nothing from the program.

- **What it keeps:** your prompts, the agent's last replies, file changes, commands with their output, errors, notes and an index of the
  project's text files.
- **Where:** in one folder on your computer, [listed by system](usage.md#what-is-stored-and-where). It is not encrypted.
- **What it reads as well:** Claude Code's transcripts and settings, to count tokens and see which tools you use.
- **Your name:** the window asks the system for your first name to greet you. It is not saved or given to agents.
- **Secrets:** known kinds are removed before saving. [Some can get through](trust.md#redaction), and personal data in your text stays.
- **What leaves your computer:** text that Memorie adds to a chat goes to your agent's provider with that chat. If you type
  `memorie keeper --run --agent claude`, your notes go to Anthropic through your own Claude Code. If you share a project's map, or
  you or your agent load a shared one, its
  purposes, links, flows and notes go to that project's Git remote, and updates follow until you turn it off. In a public repository
  they are public. Prompts, replies, command output and errors are not shared. [What is shared](trust.md#sharing-the-map).
- **How long:** until you delete it. [How to remove everything](trust.md#remove-everything). A shared map also stays in the repository and
  its clones.

The website and the downloads are served by Cloudflare, and the source by GitHub. They see the request, as with any page.
