"""Checks with real Claude chats that Memorie starts, names and remembers a project by itself.

python3 auto.py run <memorie build> --out <folder> [--only A,D,G] [--models haiku,sonnet] [--reps 1] [--jobs 6]
python3 auto.py report --out <folder>                 the table again, no new chat
python3 auto.py recheck --out <folder>                the rules again on what the chats left, no new chat
python3 auto.py compare --out <before> <after>        calls, tokens and cost of the same scenarios in two builds
python3 test_scenarios.py                             the rules on made-up results, no chat

--models all (the default) runs every scenario with Haiku and A, D and G also with Sonnet: about 17 chats.
Each case has a throwaway home. The build puts itself there with its own `install claude`; what it wrote is then given to `claude -p`,
which never loads the person's settings, hooks, skills, connectors or CLAUDE.md. Chats use the person's own sign-in, through the CLI.
The rules read files, the database and the transcript, never what the chat claims. Scenario I starts no chat and spends nothing.
"""
import argparse
import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "long")]
import run as long_run  # noqa: E402  how a chat is held and counted
import continue_run  # noqa: E402
import scenarios  # noqa: E402

PAGE = scenarios.PAGE
MODELS = {"haiku": "claude-haiku-5-5", "sonnet": "claude-sonnet-5-5"}
FIRST_PASS = [(name, "haiku") for name in ("A", "B", "C", "D", "E-yes", "E-no", "F", "G", "H", "Off", "Refused", "Sandbox")] + [("A", "sonnet"), ("D", "sonnet"), ("G", "sonnet"), ("I", "none")]
SECONDS = 300
WRITERS = ("Write", "Edit", "MultiEdit", "NotebookEdit")
REAL = Path.home()


def files_in(folder):
    # Claude Code makes an empty .claude where it runs commands, and writes each file through one called <name>.tmp.<numbers>.
    return {str(p.relative_to(folder)): p for p in folder.rglob("*") if p.is_file() and ".tmp." not in p.name and not {".git", "__pycache__", ".claude"} & set(p.relative_to(folder).parts)}


class Watch(threading.Thread):
    """When each file of a folder was first seen, twenty milliseconds apart."""

    def __init__(self, folder):
        super().__init__(daemon=True)
        self.folder, self.born, self.on, self.known = folder, {}, True, set(files_in(folder))

    def run(self):
        while self.on:
            now = time.time()
            try:
                for name in files_in(self.folder):
                    if name not in self.known:
                        self.born.setdefault(name, now)
            except OSError:  # something went away while it was read
                pass
            time.sleep(0.02)


def install(exe, case):
    """The build in a throwaway home, by its own installer. Returns the environment every Memorie process gets."""
    home = case / "home"
    (home / ".claude").mkdir(parents=True)
    (home / ".claude.json").write_text('{"mcpServers": {}}')
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "MEMORIE", "ANTHROPIC", "MCP_"))}
    env.update(PYTHONDONTWRITEBYTECODE="1", DISABLE_AUTOUPDATER="1", CLAUDE_CODE_DISABLE_AUTO_MEMORY="1", MCP_TIMEOUT="30000")
    own = dict(env, HOME=str(home), MEMORIE_HOME=str(home / ".memorie"))
    done = subprocess.run([str(exe), "install", "claude"], cwd=home, env=own, capture_output=True, text=True)
    (case / "install.txt").write_text(done.stdout + done.stderr)
    done.check_returncode()
    subprocess.run([str(exe), "update", "--off"], cwd=home, env=own, capture_output=True, check=True)  # the build under test stays
    return env, own


def agents_of(home):
    found = {}
    for path in (home / ".claude/agents").glob("*.md"):
        head, body = path.read_text().split("---\n", 2)[1:]
        given = dict(line.split(": ", 1) for line in head.splitlines() if ": " in line)
        found[given["name"]] = {"description": given["description"], "prompt": body.strip()} | (
            {"tools": [t.strip() for t in given["tools"].split(",")]} if "tools" in given else {})
    return found


def options_for(case, env, own, model, refuse=False, sandbox=False):
    """What the installer wrote, handed to one `claude -p`. Every Memorie process keeps the throwaway home."""
    home, memory = case / "home", case / "home/.memorie"
    inside = f"HOME='{home}' MEMORIE_HOME='{memory}' "
    settings = json.loads((home / ".claude/settings.json").read_text())
    for groups in settings.get("hooks", {}).values():
        for hook in (hook for group in groups for hook in group["hooks"]):
            hook["command"] = inside + hook["command"]
    private = [str(REAL / name) for name in (".claude", ".claude.json", ".memorie", "Library/Application Support/memorie")]
    long_run.merged(settings, {
        "permissions": {"allow": ["Read", "Bash", "Grep", "Glob", "Skill", "Agent", "Task", "TodoWrite", "ToolSearch", "mcp__memorie", f"Edit(/{home}/**)"],
                        "deny": [f"Edit(/{home}/.claude/**)"]},  # denying the memory here would close it to the shell too
        "sandbox": {"enabled": True, "autoAllowBashIfSandboxed": True, "allowUnsandboxedCommands": False,
                    "filesystem": {"allowWrite": [str(memory)], "denyRead": private}},
    })
    if sandbox:  # as a person has it who only turned it on: the memory is closed to the shell, and a command may ask to leave the sandbox
        settings["sandbox"] = {"enabled": True, "autoAllowBashIfSandboxed": True, "filesystem": {"denyRead": private, "denyWrite": [str(memory)]}}
    if refuse:  # the default mode with nobody to say yes: every edit is refused
        settings["permissions"]["allow"].remove(f"Edit(/{home}/**)")
        settings["sandbox"]["filesystem"]["denyWrite"] = [str(home)]
    (case / "settings.json").write_text(json.dumps(settings, indent=1))
    server = json.loads((home / ".claude.json").read_text())["mcpServers"]["memorie"]
    server.setdefault("env", {}).update(HOME=str(home), MEMORIE_HOME=str(memory))
    (case / "mcp.json").write_text(json.dumps({"mcpServers": {"memorie": server}}))
    (case / "agents.json").write_text(json.dumps(agents_of(home)))
    shell = case / "zsh"
    shell.mkdir(exist_ok=True)
    (shell / ".zshenv").write_text(f"export HOME='{home}' MEMORIE_HOME='{memory}'\nexport PATH=\"{memory}/bin:$PATH\"\n")
    env = dict(env, ZDOTDIR=str(shell), SHELL="/bin/zsh", MEMORIE_HOME=long_run.NOWHERE)
    return env, ["--model", MODELS[model], "--effort", "medium", "--max-turns", "60", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
                 "--settings", str(case / "settings.json"), "--mcp-config", str(case / "mcp.json"), "--agents", str(case / "agents.json"),
                 "--permission-mode", "default" if refuse else "dontAsk", *continue_run.ALONE]


def lay(scenario, project):
    project.mkdir(parents=True, exist_ok=True)
    for name, text in scenario.get("files", {}).items():
        (project / name).parent.mkdir(parents=True, exist_ok=True)
        (project / name).write_text(text)
    if scenario.get("git"):
        subprocess.run(["git", "init", "-q"], cwd=project, check=True)
    if scenario.get("git") == "commit":
        subprocess.run(["git", "add", "-A"], cwd=project, check=True)
        subprocess.run(["git", "-c", "user.name=Workshop", "-c", "user.email=team@workshop.invalid", "commit", "-qm", "Start"], cwd=project, check=True)


def events_of(log):
    return [json.loads(row) for row in log.read_text().splitlines() if row.startswith("{")]


def said_and_done(log):
    """The main chat's texts and tool calls, in order."""
    for event in events_of(log):
        if event.get("type") == "assistant" and not event.get("parent_tool_use_id"):
            for block in event["message"]["content"]:
                if block.get("type") == "text":
                    yield "text", block["text"]
                elif block.get("type") == "tool_use":
                    yield block["name"], block["input"]


def before_files(log):
    """What the chat said before the first call that makes a file, the page included."""
    texts = []
    for kind, value in said_and_done(log):
        if kind == "text":
            texts.append(value)
        elif kind in WRITERS:
            break
        elif kind == "Bash" and re.search(r">\s*[\w./\"'-]+\.(py|md|json|txt|toml)|\btee\b", value.get("command", "")):
            break
    return texts


def rows(base, query):
    with sqlite3.connect(f"file:{base}?mode=ro", uri=True) as db:
        db.row_factory = sqlite3.Row
        return [dict(row) for row in db.execute(query)]


def listed(memory):
    file = memory / "registry.json"
    return [str(Path(p["root"]).resolve()) for p in json.loads(file.read_text())] if file.exists() else []


def snapshot(project):
    return {name: path.read_text(errors="replace") for name, path in files_in(project).items() if path.stat().st_size < 200_000}


def facts(case, scenario):
    """What a finished run left on disk, in the words of scenarios.check()."""
    saved = json.loads((case / "run.json").read_text())
    home, project = (case / "home").resolve(), (case / "home" / scenario["where"]).resolve()
    now, start = json.loads((case / "files.json").read_text()), json.loads((case / "before.json").read_text())
    new = sorted(set(now) - set(start))
    general = scenario["where"] == "Documents"
    root, prefix = project, ""
    if general:  # the project is the folder that the change made
        inside = sorted({name.split("/")[0] for name in new if "/" in name})
        if inside:
            root, prefix = project / inside[0], inside[0] + "/"
    projects, bases = listed(case / "home/.memorie"), sorted((case / "home/.memorie/projects").glob("*/memory.db"))
    asked = " ".join(scenario["turns"][0][0].split())[:60]
    prompts = [" ".join(row["body"].split()) for base in bases for row in rows(base, "SELECT body FROM events WHERE kind = 'prompt'")]
    logs = sorted(case.glob("turn-*.jsonl"))
    sources = {name.removeprefix(prefix): text for name, text in now.items() if name.endswith(".py") and "test" not in name}
    compiles = bool(sources)
    for name, text in sources.items():
        try:
            compile(text, name, "exec")
        except SyntaxError:
            compiles = False
    return {
        "turns": [dict(turn, texts=[value for kind, value in said_and_done(log) if kind == "text"],
                       asked_out=any(kind == "Bash" and value.get("dangerouslyDisableSandbox") for kind, value in said_and_done(log))) for turn, log in zip(saved["turns"], logs)],
        "said_before_files": before_files(logs[0]), "born": {name.removeprefix(prefix): when for name, when in saved["born"].items() if name.startswith(prefix)},
        "files": sorted(now), "new": new, "changed": [name for name in now if now[name] != start.get(name)], "sources": sources, "compiles": compiles,
        "page": now.get(prefix + PAGE), "listed": str(root) in projects and (not general or root != project), "general_listed": str(project) in projects or str(home) in projects,
        "remembered": any(p.startswith(asked) for p in prompts), "memories": len(bases), "topic": scenario.get("topic"), "language": scenario.get("language", "en"),
        "notes": [note for base in bases for note in rows(base, "SELECT kind, text, author FROM notes WHERE status = 'current'")],
        "homes": [str(home), str(case), str(REAL), REAL.name], "prompts": [p for chat in scenario["turns"] for p in chat],
    }


def judge(case):
    report = json.loads((case / "report.json").read_text())
    if report["scenario"] == "I":
        return report
    found = facts(case, scenarios.SCENARIOS[report["scenario"]])
    report["checks"] = {"chat finished": all(t["ended"] is None for t in found["turns"]), **scenarios.check(report["scenario"], found)}
    if found["page"] is not None:
        report["leaks"] = scenarios.leaks(found["page"], found["homes"], found["prompts"])
        report["checks"]["J: page holds no path or personal data"] = not report["leaks"]
    report["notes"] = found["notes"]
    report["page"] = found["page"]
    report["passed"] = all(report["checks"].values())
    (case / "report.json").write_text(json.dumps(report, indent=1, ensure_ascii=False))
    return report


def helpers_of(session):
    found = []
    for path in long_run.transcripts(session)[1]:
        meta = path.with_suffix(".meta.json")
        use = long_run.total(long_run.usage_of(path))
        found.append({"type": json.loads(meta.read_text()).get("agentType") if meta.exists() else "?", "calls": use["calls"],
                      "tokens": sum(use[k] for k in continue_run.PARTS), "first": use["first"]})
    return found


def chat(exe, name, model, case, earlier=None):
    scenario = scenarios.SCENARIOS[name]
    shutil.rmtree(case, ignore_errors=True)
    case.mkdir(parents=True)
    project = case / "home" / scenario["where"]
    if earlier:  # a chat transcript and a memory name their folder, so D goes on in A's own
        live, case = case, earlier
        project = case / "home" / scenario["where"]
        for old in ("report.json", "run.json", "files.json", "before.json"):
            shutil.copy2(case / old, live / f"A-{old}")
        env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "MEMORIE", "ANTHROPIC", "MCP_"))}
        env.update(PYTHONDONTWRITEBYTECODE="1", DISABLE_AUTOUPDATER="1", CLAUDE_CODE_DISABLE_AUTO_MEMORY="1", MCP_TIMEOUT="30000")
        own = None
    else:
        live = case
        env, own = install(exe, case)
        lay(scenario, project)
        if scenario.get("before"):
            subprocess.run([str(exe), *scenario["before"]], cwd=project, env=own, capture_output=True, check=True)
    mark, started = long_run.config_hash(), time.time()
    env, options = options_for(case, env, own, model, scenario.get("refuse", False), scenario.get("sandbox", False))
    (live / "before.json").write_text(json.dumps(snapshot(project)))
    watch = Watch(project)
    watch.start()
    turns, sessions, stop = [], [], False
    for prompts in scenario["turns"]:
        session = None
        for prompt in prompts:
            if stop:
                break
            log = live / f"turn-{len(turns)}.jsonl"
            answers, _, seen, ended = long_run.converse([prompt], project, env, options + (["--resume", session] if session else []), SECONDS, log)
            session = (seen.get("init") or {}).get("session_id", "none")
            turns.append({"prompt": prompt, "answer": (answers or [""])[0], "ended": ended, "page_after": (project / PAGE).exists(), "session": session,
                          "init": seen.get("init")})
            if session not in sessions:
                sessions.append(session)
            texts = [value for kind, value in said_and_done(log) if kind == "text"]
            stop = ended is not None or (name.startswith("E") or name == "Sandbox") and len(turns) == 1 and not scenarios.lines_with_page(texts)
    watch.on = False
    watch.join()
    continue_run.settle(case / "home/.memorie")
    (live / "files.json").write_text(json.dumps(snapshot(project)))
    (live / "run.json").write_text(json.dumps({"turns": turns, "born": watch.born}, indent=1))
    spent = [continue_run.spent(s, {}) for s in sessions if long_run.transcripts(s)[0]]
    added = [continue_run.added(s) for s in sessions if long_run.transcripts(s)[0]]
    report = {"scenario": name, "model": model, "build": subprocess.run([str(exe), "version"], capture_output=True, text=True, env=dict(env, MEMORIE_HOME=long_run.NOWHERE)).stdout.strip(),
              "chats": len(sessions), "turns": len(turns), "calls": sum(s["calls"] for s in spent), "tokens": sum(s["all_tokens"] for s in spent),
              "output": sum(s["tokens"]["output"] for s in spent), "cost": sum(s["cost"] for s in spent), "first": spent[0]["main"]["first"] if spent else 0,
              "memorie_added": {k: sum(a[k] for a in added) for k in ("tokens", "cost", "calls")}, "helpers": [h for s in sessions for h in helpers_of(s)],
              "seconds": round(time.time() - started), "ended": [t["ended"] for t in turns if t["ended"]], "config_unchanged": mark == long_run.config_hash()}
    if earlier:  # judged from its own files, with the memory that A left and D went on with
        (live / "home").symlink_to(case / "home")
    (live / "report.json").write_text(json.dumps(report, indent=1))
    return judge(live)


def sent(command, own, project, event, **more):
    given = {"session_id": "auto-check", "transcript_path": str(project.parent / "none.jsonl"), "cwd": str(project), "hook_event_name": event, **more}
    return subprocess.run([*command], cwd=project, env=own, input=json.dumps(given), capture_output=True, text=True, timeout=20)


def broken(exe, case):
    """Breaks the connection in several ways and lets Memorie start as Claude Code would start it. No chat.
    With data in another place Memorie skips its daily turn, so that turn is run here by its own command, with updates off."""
    shutil.rmtree(case, ignore_errors=True)
    case.mkdir(parents=True)
    checks, details, seconds = {}, {}, 0

    def hooks(settings):
        return sorted(settings.get("hooks", {}))

    def drop(settings, server):
        whole = json.loads(settings.read_text())
        del whole["hooks"]["PostToolUse"]
        settings.write_text(json.dumps(whole))

    def drop_all(settings, server):
        whole = json.loads(settings.read_text())
        del whole["hooks"]
        settings.write_text(json.dumps(whole))

    def cut(settings, server):
        settings.write_text(settings.read_text()[:400])

    def unserve(settings, server):
        server.write_text('{"mcpServers": {}}')

    def unskill(settings, server):
        shutil.rmtree(settings.parent / "skills")

    def leave(settings, server):
        subprocess.run([str(exe), "uninstall", "claude"], env=current["own"], cwd=current["project"], capture_output=True, check=True)

    current = {}
    for name, damage in (("one missing hook comes back", drop), ("all hooks missing come back", drop_all), ("damaged settings are repaired", cut), ("a missing server comes back", unserve),
                         ("missing skills come back", unskill), ("what a person removed stays away", leave)):
        place = case / damage.__name__
        place.mkdir()
        _, own = install(exe, place)
        project = place / "home/Projects/taller"
        lay(scenarios.SCENARIOS["I"], project)
        settings, server, skill = place / "home/.claude/settings.json", place / "home/.claude.json", place / "home/.claude/skills/memorie/SKILL.md"
        whole = json.loads(settings.read_text())
        command = [whole["hooks"]["SessionStart"][0]["hooks"][0]["command"].split()[0], "hook", "claude"]
        current.update(own=own, project=project)
        sent(command, own, project, "SessionStart", source="startup")  # an ordinary start before anything breaks
        damage(settings, server)
        launcher = Path(command[0]) if Path(command[0]).exists() else exe

        def sound():
            try:
                now, servers = json.loads(settings.read_text()), json.loads(server.read_text()).get("mcpServers", {})
            except (ValueError, OSError):
                return False
            return hooks(now) == hooks(whole) and "memorie" in servers and skill.exists()

        def bare():
            now = json.loads(settings.read_text()) if settings.exists() else {}
            return "memorie" not in json.dumps(now.get("hooks", {})) and "memorie" not in json.loads(server.read_text()).get("mcpServers", {}) and not skill.exists()

        # What still starts when a part is broken: the hooks of an open chat and the server.
        run = [str(launcher), "hook", "claude"]
        sent(run, own, project, "SessionStart", source="startup")
        sent(run, own, project, "UserPromptSubmit", prompt="Haz que el programa escriba la fecha")
        sent(run, own, project, "Stop")
        serve = subprocess.Popen([str(launcher), "mcp"], cwd=project, env=own, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        serve.stdin.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "auto", "version": "1"}}}) + "\n")
        serve.stdin.flush()
        began, by = time.time(), "a chat"
        while time.time() < began + 3 and (damage is leave or not sound()):
            time.sleep(0.2)
        serve.kill()
        if damage is leave or not sound():
            subprocess.run([str(exe), "update", "--auto"], cwd=project, env=own, capture_output=True, timeout=60)
            by = "the daily turn"
        checks[name] = bare() if damage is leave else sound()
        details[name] = by if checks[name] else "nothing"
        seconds += time.time() - began
        subprocess.run(["pkill", "-f", str(place)], capture_output=True)
    report = {"scenario": "I", "model": "none", "build": "", "chats": 0, "turns": 0, "calls": 0, "tokens": 0, "output": 0, "cost": 0, "first": 0,
              "memorie_added": {"tokens": 0, "cost": 0, "calls": 0}, "helpers": [], "seconds": round(seconds), "repaired_by": details, "ended": [], "config_unchanged": True,
              "checks": checks, "passed": all(checks.values())}
    (case / "report.json").write_text(json.dumps(report, indent=1))
    return report


def line_of(r):
    failed = [k for k, ok in r["checks"].items() if not ok]
    mark = "info" if r["scenario"] == "H" else "PASS" if r["passed"] else "FAIL"
    helpers = "  subagents " + ", ".join(f"{h['type']} {h['calls']} calls {h['tokens']:,} tokens" for h in r["helpers"]) if r["helpers"] else ""
    return (f"{r['scenario']:<8}{r['model']:<7} {mark}  rules {len(r['checks']) - len(failed)}/{len(r['checks'])}  {r['calls']:>3} calls  {r['tokens']:>9,} tokens  cost {r['cost']:>8,}"
            f"  first {r['first']:>6,}  Memorie added {r['memorie_added']['tokens']:>6,}  {r['seconds']:>4} s{helpers}"
            + (f"\n       failed: {'; '.join(failed)}" if failed else "") + (f"\n       leaks: {r['leaks']}" if r.get("leaks") else "")
            + (f"\n       repaired by: {r['repaired_by']}" if r.get("repaired_by") and any(r["checks"].values()) else "")
            + (f"\n       ended: {r['ended']}" if r["ended"] else "") + ("" if r["config_unchanged"] else "\n       THE REAL CONFIGURATION CHANGED DURING THIS RUN"))


def reports(out):
    return [json.loads(p.read_text()) for p in sorted(out.glob("*/report.json"))]


def show(out):
    found = reports(out)
    for r in found:
        print(line_of(r))
    print(f"\n{sum(r['passed'] for r in found if r['scenario'] != 'H')}/{sum(r['scenario'] != 'H' for r in found)} passed, {sum(r['chats'] for r in found)} chats, "
          f"{sum(r['tokens'] for r in found):,} tokens. cost: input + 1.25 cache writes + 0.1 cache reads + 5 output, each chat with a cold start.")


def compare(before, after):
    """Means of the scenarios both builds ran, with the same number of turns or not: a longer talk costs more by itself, so it is marked."""
    sides = []
    for out in (before, after):
        groups = {}
        for r in reports(out):
            if r["scenario"] != "I":
                groups.setdefault((r["scenario"], r["model"]), []).append(r)
        sides.append(groups)

    def mean(group, pick):
        return sum(map(pick, group)) / len(group)

    def change(old, new):
        return f"{old:,.0f} > {new:,.0f}" + (f" ({100 * (new / old - 1):+.0f}%)" if old else "")

    figures = (("calls", lambda r: r["calls"]), ("tokens", lambda r: r["tokens"]), ("cost", lambda r: r["cost"]), ("first", lambda r: r["first"]),
               ("Memorie added", lambda r: r["memorie_added"]["tokens"]))
    print("scenario      " + "".join(f"{name:>30}" for name, _ in figures))
    for key in sorted(sides[0].keys() & sides[1].keys()):
        a, b = sides[0][key], sides[1][key]
        row = "".join(f"{change(mean(a, pick), mean(b, pick)):>30}" for _, pick in figures)
        print(f"{key[0]:<6}{key[1]:<8}{row}" + ("" if mean(a, lambda r: r["turns"]) == mean(b, lambda r: r["turns"]) else "  other number of turns"))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=("run", "report", "recheck", "compare"))
    parser.add_argument("memorie", nargs="?", type=Path)
    parser.add_argument("--out", type=Path, nargs="+", required=True)
    parser.add_argument("--only")
    parser.add_argument("--models", default="all")
    parser.add_argument("--reps", type=int, default=1)
    parser.add_argument("--jobs", type=int, default=6)
    options = parser.parse_args()
    out = options.out[0].resolve()
    if options.what == "compare":
        return compare(*options.out)
    if options.what == "recheck":
        for path in out.glob("*/report.json"):
            judge(path.parent)
    if options.what != "run":
        return show(out)
    if not (options.memorie and options.memorie.is_file()):
        parser.error("the path of a Memorie build is needed")
    exe = options.memorie.resolve()
    only = options.only.split(",") if options.only else None
    if options.models == "all":
        plan = [(n, m) for n, m in FIRST_PASS if not only or n in only]
    else:
        plan = [(n, m) for m in options.models.split(",") for n in scenarios.SCENARIOS if n != "I" and (not only or n in only)]
    stop = threading.Event()

    def one(name, model, rep):
        case = out / f"{name}-{model}-{rep}"
        if stop.is_set():
            return print(f"{case.name}: not started, usage limit", flush=True)
        if name == "I":
            report = broken(exe, case)
        else:
            first = out / f"A-{model}-{rep}" if name == "D" else None
            if first and not (first / "report.json").exists():
                return print(f"{case.name}: needs {first.name}", flush=True)
            report = chat(exe, name, model, case, first)
            if any(re.search(r"(usage|hit your).*limit|limit.*reset", str(e), re.I) for e in report["ended"]):
                stop.set()
        print(line_of(report), flush=True)

    def work(job):
        for name, model, rep in job:
            try:
                one(name, model, rep)
            except Exception as error:  # one broken case must not stop the others
                print(f"{name}-{model}-{rep} broken: {error!r}", flush=True)

    jobs = []
    for rep in range(1, options.reps + 1):
        for name, model in plan:
            if name == "D" and ("A", model) in plan:
                continue
            jobs.append([(name, model, rep)] + ([("D", model, rep)] if name == "A" and ("D", model) in plan else []))
    out.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(options.jobs) as pool:
        list(pool.map(work, jobs))
    print()
    show(out)


if __name__ == "__main__":
    main()
