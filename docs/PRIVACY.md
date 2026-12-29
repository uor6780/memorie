# Privacy

**We keep nobody's data.** Each person runs their own Memorie on their own computer and controls it. There is no account, no server and
no telemetry, and the makers of Memorie receive nothing from the program.

## You control it

- **See it:** in the window, or with `memorie notes`, `memorie show <id>` and `memorie export`.
- **Erase it:** a project, with the bin button in the window; everything, by [deleting one folder](trust.md#remove-everything). It is kept
  until you do, except the oldest long command outputs, [past 256 MB in a project](usage.md#what-is-stored-and-where).
- **Disconnect it:** `memorie uninstall <agent>`.
- **Choose how it updates.** New versions install themselves. `memorie update --off` stops that, and then it asks for nothing; `memorie update` installs one
  by hand. [How](usage.md#update).

- **Choose what it does alone.** [Each automatic step and how to turn it off](usage.md#what-happens-by-itself).

## What it writes in your project

One file, `MEMORIE.md`: in a new project by itself, in an existing one only if you say yes. Claude writes what the project is; Memorie adds what the folders are for and
how an agent carries on. Memorie's part never has your chats, errors or paths in your home folder, and known kinds
of secrets are removed from it. It does not look for names or other personal data. If you commit the file,
whoever can read the repository can read it. `memorie page --off` stops new pages and offers; a page that is already there is kept current until you delete it.

## What it keeps

- **What was said:** every message you write to a connected agent and its last reply in each turn, whole and word for word except for the
  secrets that are [recognised and removed](trust.md#redaction). From Claude Code's own record of the
  chat it also keeps what you typed while the agent worked, your answers to its questions, its list of tasks, and its last words in a chat
  that was closed in the middle. All of it is kept until you erase the project, so that a new chat can go on where another one ended.
- **In which folders:** projects with Git, and other folders where a connected agent creates or changes a file, but not your home folder, Desktop, Documents or Downloads themselves. If a chat starts
  outside a project and then makes one, what was said earlier in it, also about other things, is kept there too, with known secrets removed. If it goes on to a second
  project, or to one that was there before the chat, that one gets the words from the request that led there. What you said in a chat opened in one project is not copied to another. A chat outside any project that never makes one leaves nothing in Memorie.
- **Which project a chat went to:** when that is not the folder it was opened in, a small file in `chats/` with the path of the project and none of
  your words. Those older than 30 days are deleted by the daily tidying, also when that is turned off. Erasing the project
  takes the path out at once and leaves an empty file, so that the same chat does not carry its earlier words to another project.
- **What was done:** file changes, commands with their output, errors, notes, the state of a chat or subagent before it is compacted, and an
  index of the project's text files.
- **To know the folder again:** if you move it or clone it anew, its path, its number on the disk, some commit names and a hash of its remote's
  address.
- **Where:** all of it in [one folder on your computer](usage.md#what-is-stored-and-where), with one database for each project.
- **If the app fails:** the last failure, in `app-fault.txt` in the same folder. It is sent to nobody.
- **What it only reads:** the rest of Claude Code's transcripts, and its settings, to count tokens and see which tools you use, and your first name, which
  the window asks the system for to greet you. The name is not saved or given to agents.

## How it is secured

- **Secrets:** known kinds of passwords, keys and tokens are replaced with `[redacted]` before saving, and files that usually hold them are not
  indexed. [What that covers](trust.md#redaction).
- **Access:** the folder and its databases can be opened only by your user account. They are not encrypted by Memorie; FileVault, in the
  settings of your Mac, encrypts the whole disk.
- **Network:** each time you open the app, and otherwise at most every three hours, it runs the `curl` of macOS to ask getmemorie.pages.dev for a new version, and downloads it if there is one. The
  request carries nothing about you, your computer or your projects. As with any page, Cloudflare, which hosts the site, sees the connection and
  the address it comes from. Its window can load nothing from outside.
- **Updates:** a new version is installed only if it is signed with the key of Memorie's releases. [What is checked](trust.md#network).
- **Downloads:** the installer checks the SHA-256 and the app's signature seal, and every release on GitHub from 0.1.1 carries
  [proof of the source it was built from](trust.md#check-it-yourself).

## When text leaves your computer

1. **Your agent.** What Memorie adds to a chat goes to that agent's provider with the chat. That can include what you said in earlier chats of
   the same project, also when those were with another agent, and so with another provider. The same happens with your notes if you run
   `memorie keeper --run --agent claude`, which asks your own Claude Code.
2. **A map you share or join.** The project's purposes, links, flows and notes go to its Git repository, and updates follow until
   `memorie share --off`. Whoever can read the repository can read them, and copies stay there. You join a map only if you say yes: your agent
   recommends it once, and a no is remembered. Prompts, replies, command output and errors are never part of it. [What is shared](trust.md#sharing-the-map).

The website, the downloads and the question for a new version are served by Cloudflare, and the source by GitHub. They see the request, as with any page.
