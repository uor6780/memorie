# Privacy

**We keep nobody's data.** Each person runs their own Memorie on their own computer and controls it. There is no account, no server and
no telemetry, and the makers of Memorie receive nothing from the program.

## You control it

- **See it:** in the window, or with `memorie notes`, `memorie show <id>` and `memorie export`.
- **Erase it:** a project, with the bin button in the window; everything, by [deleting one folder](trust.md#remove-everything). It is kept
  until you do, except the oldest long command outputs, [past 256 MB in a project](usage.md#what-is-stored-and-where).
- **Disconnect it:** `memorie uninstall <agent>`.
- **Update it when you want.** New versions improve Memorie. It never looks for them or installs them by itself: [you do](usage.md#update).

## What it keeps

- **In the memory:** your prompts, the agent's last replies, file changes, commands with their output, errors, notes, a summary of the state of a chat before it is
  compacted, and an index of the project's text files. It is [one folder on your computer](usage.md#what-is-stored-and-where).
- **If the app fails:** the last failure, in `app-fault.txt` in the same folder. It is sent to nobody.
- **What it only reads:** Claude Code's transcripts and settings, to count tokens and see which tools you use, and your first name, which
  the window asks the system for to greet you. The name is not saved or given to agents.

## How it is secured

- **Secrets:** known kinds of passwords, keys and tokens are replaced with `[redacted]` before saving, and files that usually hold them are not
  indexed. [What that covers](trust.md#redaction).
- **Access:** the folder and its databases can be opened only by your user account. They are not encrypted by Memorie; FileVault, in the
  settings of your Mac, encrypts the whole disk.
- **Network:** the program has no code to open connections, and its window can load nothing from outside.
- **Downloads:** the installer checks the SHA-256 and the app's signature seal, and every release from 0.1.1 carries
  [proof of the source it was built from](trust.md#check-it-yourself).

## When text leaves your computer

1. **Your agent.** What Memorie adds to a chat goes to that agent's provider with the chat. The same happens with your notes if you run
   `memorie keeper --run --agent claude`, which asks your own Claude Code.
2. **A map you share or join.** The project's purposes, links, flows and notes go to its Git repository, and updates follow until
   `memorie share --off`. Whoever can read the repository can read them, and copies stay there. You join a map only if you say yes: your agent
   recommends it once, and a no is remembered. Prompts, replies, command output and errors are never part of it. [What is shared](trust.md#sharing-the-map).

The website and the downloads are served by Cloudflare, and the source by GitHub. They see the request, as with any page.
