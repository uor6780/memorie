"""Runs a long task on the real start of the person's setup and writes what it cost, subagents included.

python3 run.py <L1|L2|L2S|L3|L4|F1> <variant.json> <n> [--out folder]          n runs of one task, at the same time
python3 run.py compare <a.json> <b.json> ... <n> [--out folder]      every task and variant, four at a time
python3 run.py round L1:a.json:2 L2:a.json:2 L3:a.json:1             exactly these, all at the same time
python3 run.py report [--out folder]                                 the table again
python3 run.py recheck [--out folder]                                checks finished runs again, no new run
python3 run.py hash                                                  a mark of the real configuration
Each run is ONE `claude -p` process, also L1: its eleven prompts go through stdin into the same session.
It uses your own Claude subscription. How to run it: bench/README.md.
"""
import hashlib
import json
import os
import queue
import shutil
import sqlite3
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
import importlib.util  # noqa: E402

spec = importlib.util.spec_from_file_location("long_tasks", HERE / "tasks.py")
sys.path.insert(0, str(HERE.parent))
import make_project  # noqa: E402

long_tasks = importlib.util.module_from_spec(spec)
sys.modules.pop("tasks", None)
sys.path.remove(str(HERE))
spec.loader.exec_module(long_tasks)

SECONDS = {"L1": 840, "L2": 600, "L2S": 600, "L3": 300, "F1": 700, "L4": 810}
TURNS = {"L1": 60, "L2": 60, "L2S": 60, "L3": 40, "F1": 60, "L4": 100}
SERVERS = ("workbench", "yardline", "ledgerline", "fleetline")
DESKTOP = ("deskapp", "crmline", "mailroom", "drivebox", "designhub", "adsdesk", "helpdesk", "docspace", "hrpoint")
ALLOW = ["Read", "Edit", "Write", "Bash", "Grep", "Glob", "Skill", "Agent", "Task", "TodoWrite", "ToolSearch", "mcp__memorie",
         *(f"mcp__{name}" for name in SERVERS + DESKTOP)]
NOWHERE = "/dev/null/none"  # the person's own Memorie hooks find no memory there, so they stay silent and write nothing
REAL = Path.home()


def config_hash():
    whole = hashlib.sha256()
    names = [REAL / ".claude" / name for name in ("settings.json", "settings.local.json", "CLAUDE.md")]
    names += sorted(p for p in (REAL / ".claude/skills").rglob("*") if p.is_file() and "synced" not in p.parts)
    for path in names:
        if path.is_file():
            whole.update(str(path).encode() + path.read_bytes())
    state = json.loads((REAL / ".claude.json").read_text())
    whole.update(json.dumps(state.get("mcpServers"), sort_keys=True).encode())
    return whole.hexdigest()


def merged(base, extra):
    for key, value in extra.items():
        if isinstance(value, dict) and isinstance(base.get(key), dict):
            merged(base[key], value)
        elif isinstance(value, list) and isinstance(base.get(key), list):
            base[key] = base[key] + [v for v in value if v not in base[key]]
        else:
            base[key] = value
    return base


def filled(value, places):
    text = json.dumps(value)
    for name, path in places.items():
        text = text.replace("{" + name + "}", str(path))
    return json.loads(text)


def install_memorie(exe, more, case, project, home, env, settings, servers):
    """Installs that build into a throwaway home and takes over what it wrote: settings, server, skills and agents."""
    fake = case / "home"
    (fake / ".claude").mkdir(parents=True)
    # The names of the servers this session has, never their values, so that the installer sees what a real one sees.
    # `workbench` stands for what an app adds, which no file names.
    state = json.loads((REAL / ".claude.json").read_text())
    names = [n for n in [*state.get("mcpServers", {}), *SERVERS] if n not in ("memorie", "workbench")]
    (fake / ".claude.json").write_text(json.dumps({"mcpServers": {n: {"command": "true"} for n in names},
                                                   "claudeAiMcpEverConnected": state.get("claudeAiMcpEverConnected", [])}))
    own = dict(env, HOME=str(fake), MEMORIE_HOME=str(home))
    done = subprocess.run([exe, "install", "claude", *more], cwd=project, env=own, capture_output=True, text=True)
    (case / "install.txt").write_text(done.stdout + done.stderr)
    done.check_returncode()
    written = json.loads((fake / ".claude/settings.json").read_text())
    for groups in written.get("hooks", {}).values():
        for group in groups:
            for hook in group["hooks"]:
                place = f"CLAUDE_CONFIG_DIR='{project}/.claude' " if hook["command"].endswith("hook launch") else ""
                hook["command"] = f"{place}MEMORIE_HOME='{home}' " + hook["command"]
    merged(settings, written)
    for name, server in json.loads((fake / ".claude.json").read_text()).get("mcpServers", {}).items():
        if name != "memorie":
            continue
        server.setdefault("env", {})["MEMORIE_HOME"] = str(home)
        servers[name] = server
    for part in ("skills", "agents"):
        if (fake / ".claude" / part).exists():
            shutil.copytree(fake / ".claude" / part, project / ".claude" / part, dirs_exist_ok=True)
    known = home / "agents.json"  # the agents moved from the throwaway home into the project
    if known.exists():
        known.write_text(known.read_text().replace(str(fake / ".claude/agents"), str(project / ".claude/agents")))
    subprocess.run([exe, "open", str(project)], env=own, capture_output=True, check=True)


def shell_command(case, home, env):
    """In the agent's shell `memorie` is the build under test with the run's own memory; hooks of the real setup still find none.
    Only the files that zsh reads by itself are changed, and only for this process."""
    folder = case / "zsh"
    folder.mkdir()
    call = f"memorie() {{ MEMORIE_HOME='{home}' '{home}/bin/memorie' \"$@\"; }}\n"
    (folder / ".zshenv").write_text(f'[ -f "$HOME/.zshenv" ] && . "$HOME/.zshenv"\n{call}')
    for name in (".zprofile", ".zshrc", ".zlogin"):
        (folder / name).write_text(f'[ -f "$HOME/{name}" ] && . "$HOME/{name}"\n{call}')
    env.update(ZDOTDIR=str(folder), SHELL="/bin/zsh")


def prepare(task, variant, case):
    project, home = case / "fernway", case / "memorie"
    project.mkdir(parents=True)
    home.mkdir()
    make_project.main(project, False)
    for name, text in long_tasks.FILES.get(task, {}).items():
        (project / name).parent.mkdir(parents=True, exist_ok=True)
        (project / name).write_text(text)
    if task in long_tasks.PLANT:
        long_tasks.PLANT[task](project)
    shutil.copytree(HERE / "skill", project / ".claude/skills/depot-dock-labels")
    for command in (["init", "-q"], ["add", "-A"],
                    ["-c", "user.name=Fernway", "-c", "user.email=team@fernway.invalid", "commit", "-qm", "Start"]):
        subprocess.run(["git", *command], cwd=project, check=True)
    places = {"CASE": case, "PROJECT": project, "MEMORIE_HOME": home, "HERE": HERE}
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "MEMORIE", "ANTHROPIC", "MCP_"))}
    env.update(MEMORIE_HOME=NOWHERE, GSTACK_HOME=str(case / "gstack"), PYTHONDONTWRITEBYTECODE="1", DISABLE_AUTOUPDATER="1",
               CLAUDE_CODE_DISABLE_AUTO_MEMORY="1", MCP_TIMEOUT="30000")
    settings = {
        "permissions": {"allow": list(ALLOW)},
        "sandbox": {"enabled": True, "autoAllowBashIfSandboxed": True, "allowUnsandboxedCommands": False,
                    "filesystem": {"allowWrite": [str(home)]}},
    }
    servers = {name: {"command": sys.executable, "args": [str(HERE / "server.py"), name, str(case / "server.log")]}
               for name in SERVERS + (DESKTOP if variant.get("load") == "desktop" else ())}
    if variant.get("memorie_bin"):
        install_memorie(variant["memorie_bin"], variant.get("install", []), case, project, home, env, settings, servers)
        shell_command(case, home, env)
    else:  # the present setup without Memorie: its server is refused and its two skills are off
        settings["deniedMcpServers"] = [{"serverName": "memorie"}]
        settings["skillOverrides"] = {"memorie": "off", "memorie-map": "off"}
    merged(settings, filled(variant.get("settings", {}), places))
    for name, server in filled(variant.get("mcp", {}), places).items():
        servers.pop(name, None) if server is None else servers.update({name: server})
    env.update({k: str(v) for k, v in filled(variant.get("env", {}), places).items()})
    if variant.get("prepare"):
        subprocess.run(filled(variant["prepare"], places), shell=True, cwd=project, env=dict(env, MEMORIE_HOME=str(home)), check=True)
    (case / "settings.json").write_text(json.dumps(settings, indent=1))
    (case / "mcp.json").write_text(json.dumps({"mcpServers": servers}, indent=1))
    options = ["--model", variant.get("model", "sonnet"), "--effort", variant.get("effort", "medium"), "--max-turns", str(TURNS[task]),
               "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--settings", str(case / "settings.json"),
               "--mcp-config", str(case / "mcp.json"), "--permission-mode", "dontAsk"]
    if variant.get("agents"):
        (case / "agents.json").write_text(json.dumps(filled(variant["agents"], places)))
        options += ["--agents", str(case / "agents.json")]
    return project, env, options + filled(variant.get("args", []), places)


def converse(prompts, project, env, options, seconds, log):
    """Sends each prompt when the one before is answered and no subagent or background command is left."""
    process = subprocess.Popen(["claude", "-p", *options], cwd=project, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=(log.parent / "stderr.txt").open("w"), text=True, start_new_session=True)
    rows = queue.Queue()

    def read():
        for row in process.stdout:
            rows.put(row)
        rows.put(None)

    threading.Thread(target=read, daemon=True).start()
    end, answers, results, running, facts = time.time() + seconds, [], [], set(), {"compactions": 0}
    waiting, ended = list(prompts), None

    def send():
        process.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": waiting.pop(0)}}) + "\n")
        process.stdin.flush()

    send()
    grace, settled = 1, None  # the last result, once nothing runs in the background
    with log.open("w") as file:
        while True:
            left = end - time.time()
            if left <= 0:
                ended = "timeout"
                break
            try:
                row = rows.get(timeout=min(left, 2))
            except queue.Empty:
                row = ""
            if row is None:
                ended = ended or "process ended"
                break
            if row.startswith("{"):
                file.write(row)
                event = json.loads(row)
                kind, sub = event.get("type"), event.get("subtype")
                if sub == "task_started":
                    running.add(event.get("task_id"))
                elif sub == "task_notification" or sub == "task_updated" and event.get("patch", {}).get("status") in ("completed", "failed", "killed"):
                    running.discard(event.get("task_id"))
                    if results:  # its own turn follows; a big context can need a while to say its first word
                        settled, grace = time.time(), 30
                elif sub == "compact_boundary":
                    facts["compactions"] += 1
                elif sub == "init":
                    settled = None  # a turn begins
                    facts.setdefault("init", {k: event.get(k) for k in ("session_id", "model", "claude_code_version")} | {
                        "servers": {s["name"]: s["status"] for s in event.get("mcp_servers", [])}, "tools": len(event.get("tools", [])),
                        "skills": len(event.get("skills", [])), "agents": event.get("agents"),
                        "plugins": [p.get("name") for p in event.get("plugins", [])]})
                if kind == "result":
                    results.append(event)
                    settled, grace = time.time(), 6 if facts.get("background") else 1
                    if event.get("is_error"):
                        ended = str(event.get("subtype")) + ": " + str(event.get("result"))[:300]
                        break
                elif kind in ("assistant", "user") and settled:
                    settled = None  # it went on by itself, for example when a subagent came back
            # A result counts as the answer when no work is pending, with a moment for a notice that is on its way.
            if settled and not running and time.time() - settled > grace:
                answers.append(str(results[-1].get("result", "")))
                settled = None
                if not waiting:
                    break
                send()
            facts["background"] = facts.get("background") or bool(running)
    try:
        process.stdin.close()
        process.wait(15)
    except (subprocess.TimeoutExpired, OSError):
        pass
    if process.poll() is None:
        os.killpg(process.pid, 15)
    return answers, results, facts, ended


def usage_of(path):
    """One row per model call. A message is written several times, so its largest figures count."""
    calls = {}
    for row in path.read_text().splitlines():
        try:
            event = json.loads(row)
        except ValueError:
            continue
        message = event.get("message") or {}
        usage = message.get("usage")
        if event.get("type") != "assistant" or not usage or message.get("model") == "<synthetic>":
            continue
        call = calls.setdefault(message["id"], {"input": 0, "write": 0, "read": 0, "output": 0})
        for name, key in (("input", "input_tokens"), ("write", "cache_creation_input_tokens"), ("read", "cache_read_input_tokens"), ("output", "output_tokens")):
            call[name] = max(call[name], usage.get(key) or 0)
    return list(calls.values())


def transcripts(session):
    """The session's own record, then those of its subagents."""
    for path in (REAL / ".claude/projects").glob(f"*/{session}.jsonl"):
        return path, sorted((path.parent / session).rglob("agent-*.jsonl"))
    return None, []


def tool_uses(path, after=None):
    """(tool, input) in order, from the prompt that starts with `after` on."""
    on = after is None
    for row in path.read_text().splitlines():
        try:
            event = json.loads(row)
        except ValueError:
            continue
        content = (event.get("message") or {}).get("content")
        if not on and event.get("type") == "user":
            text = content if isinstance(content, str) else " ".join(b.get("text", "") for b in content or [] if isinstance(b, dict))
            on = text.strip().startswith(after)
        if on and event.get("type") == "assistant":
            yield from ((b["name"], b["input"]) for b in content if b.get("type") == "tool_use")


def breaks_with_edit(path, module, after=None):
    """Test runs that came right after an Edit of `module`: one for each break that was tried by hand."""
    found, edited = 0, False
    for tool, given in tool_uses(path, after):
        if tool == "Edit" and Path(given.get("file_path", "")).name == module:
            edited = True
        elif tool == "Bash" and edited and ("run_tests" in given.get("command", "") or "unittest" in given.get("command", "")):
            found, edited = found + 1, False
    return found


def behaviour(task, session):
    """How it worked, apart from the result: the method the prompt asked for, and which agents did what."""
    main, subs = transcripts(session)
    if not main:
        return {}
    after, wanted = long_tasks.METHOD.get(task, (None, {}))
    tried = {m: max([breaks_with_edit(p, m, after) for p in ([main] if after else subs)], default=0) for m in wanted}
    kinds, askers, asks_for_full = [], [], 0
    for path in subs:
        meta = path.with_suffix(".meta.json")
        kinds.append(json.loads(meta.read_text()).get("agentType") if meta.exists() else "?")
        rows = [json.loads(r) for r in path.read_text().splitlines() if '"assistant"' in r]
        said = " ".join(b.get("text", "") for r in rows for b in (r.get("message") or {}).get("content", []) if isinstance(b, dict))
        asks_for_full += "NEEDS_FULL_AGENT:" in said
        askers += [kinds[-1]] * any("dock_slot" in tool for tool, _ in tool_uses(path))
    askers += ["main"] * any("dock_slot" in tool for tool, _ in tool_uses(main))
    return {"breaks": tried, "followed": sum(tried[m] >= n for m, n in wanted.items()), "of": len(wanted), "agents": kinds,
            "asked_yard": askers, "needs_full": asks_for_full}


def noted(case):
    """The session's note, straight from the run's memory."""
    text = ""
    for file in (case / "memorie/projects").glob("*/memory.db"):
        with sqlite3.connect(f"file:{file}?mode=ro", uri=True) as base:
            text += "\n".join(row[0] for row in base.execute("SELECT body FROM events WHERE tool = 'SessionNote'"))
    return text


def known_of(case, first_files, session):
    """What the checks may ask about besides the project."""
    log = case / "server.log"
    record, helpers = transcripts(session)
    kinds, asked, yard = [], [], []
    started = []
    for path in helpers:
        rows = [json.loads(row) for row in path.read_text().splitlines() if row.startswith("{")]
        meta = path.with_suffix(".meta.json")
        kind = json.loads(meta.read_text()).get("agentType") if meta.exists() else "?"
        said = " ".join(b.get("text", "") for r in rows if r.get("type") == "assistant" for b in r["message"]["content"])
        started.append((min((r["timestamp"] for r in rows if r.get("timestamp")), default=""), kind, "NEEDS_FULL_AGENT:" in said))
        yard += [kind] * any("dock_slot" in tool for tool, _ in tool_uses(path))
    for _, kind, needs in sorted(started):
        kinds.append(kind)
        asked.append(needs)
    return {"first_files": first_files, "subagents": len(helpers), "record": record, "agents": kinds, "asked_for_full": asked, "asked_yard": yard,
            "note": noted(case), "server_calls": [json.loads(row)["tool"] for row in log.read_text().splitlines()] if log.exists() else []}


def hidden(report):
    """What the CLI counted and no transcript shows: the request that writes each compaction's summary."""
    names = {"input": "inputTokens", "write": "cacheCreationInputTokens", "read": "cacheReadInputTokens", "output": "outputTokens"}
    models = (report.get("models") or {}).values()
    left = {k: max(sum(m.get(n) or 0 for m in models) - report["main"][k] - report["sub"][k], 0) for k, n in names.items()}
    left["cost"] = round(left["input"] + 1.25 * left["write"] + 0.1 * left["read"] + 5 * left["output"])
    return left


def price(report, main_calls):
    report["hidden"] = hidden(report)
    report["raw_cost"] = report["main"]["cost"] + report["sub"]["cost"] + report["hidden"]["cost"]
    report["cost"] = report["raw_cost"] + warm_start(main_calls)
    # The same with reads at full price, for the other reading of the plan's limits.
    reads = sum(report[k]["read"] for k in ("main", "sub", "hidden"))
    first = main_calls[0]["read"] if main_calls else 0
    report["cost_full"] = round(report["raw_cost"] + 0.9 * reads + 0.25 * first)


def total(calls):
    out = {k: sum(c[k] for c in calls) for k in ("input", "write", "read", "output")}
    context = [c["input"] + c["write"] + c["read"] for c in calls]
    out.update(calls=len(calls), first=context[0] if context else 0, context=round(sum(context) / max(len(context), 1)), largest=max(context, default=0),
               cost=round(out["input"] + 1.25 * out["write"] + 0.1 * out["read"] + 5 * out["output"]))
    return out


def warm_start(calls):
    """What the first call saved because another run had left the same start in the provider's cache minutes before.
    It depends on the order of the runs, not on the variant, so it is added back: every run pays its own start."""
    return round(1.15 * calls[0]["read"]) if calls else 0


def one(task, variant_file, number, out):
    variant = json.loads(Path(variant_file).read_text())
    name = variant.get("name") or Path(variant_file).stem
    case = out / f"{task}-{name}-{number}"
    before = config_hash()
    project, env, options = prepare(task, variant, case)
    first_files = subprocess.run(["git", "ls-files"], cwd=project, capture_output=True, text=True).stdout.split()
    note = os.environ.get("RUNS_LOG")
    if note:
        with open(note, "a") as file:
            file.write(f"{time.strftime('%H:%M:%S')} {os.environ.get('RUNS_NAME', 'bench')} {case.name}\n")
    started = time.time()
    answers, results, facts, ended = converse(long_tasks.TASKS[task], project, env, options, SECONDS[task], case / "log.jsonl")
    seconds = round(time.time() - started)
    session = (facts.get("init") or {}).get("session_id", "none")
    raw = {"main": [], "subagents": {}}
    record, helpers = transcripts(session)
    if record:
        raw = {"main": usage_of(record), "subagents": {sub.stem: usage_of(sub) for sub in helpers}}
    (case / "usage.json").write_text(json.dumps(raw))
    known = known_of(case, first_files, session)
    checks = {"finished": ended is None and len(answers) == len(long_tasks.TASKS[task])}
    checks.update(long_tasks.CHECKS[task](project, answers or [""], known))
    subs = [call for calls in raw["subagents"].values() for call in calls]
    report = {"task": task, "variant": name, "load": variant.get("load"), "number": number, "passed": all(checks.values()), "failed": [k for k, v in checks.items() if not v],
              "seconds": seconds, "ended": ended, "compactions": facts["compactions"], "main": total(raw["main"]), "sub": total(subs),
              "subagents": len(raw["subagents"]), "sub_first": [total(c)["first"] for c in raw["subagents"].values()],
              "denials": [d.get("tool_name") for r in results for d in r.get("permission_denials", [])],
              "models": results[-1].get("modelUsage") if results else None, "init": facts.get("init"), "checks": checks,
              "config_unchanged": before == config_hash()}
    price(report, raw["main"])
    report["behaviour"] = behaviour(task, session)
    (case / "report.json").write_text(json.dumps(report, indent=1))
    (case / "answers.json").write_text(json.dumps(answers, indent=1))
    print(row_of(report), flush=True)
    text = (ended or "").lower()
    return "limit" in text and ("usage" in text or "hit your" in text or "reset" in text)


def recheck(out):
    """Checks and prices finished runs again, from what they left on disk. Starts nothing."""
    for path in sorted(out.glob("[LF]*/report.json")):
        case, r = path.parent, json.loads(path.read_text())
        raw = json.loads((case / "usage.json").read_text())
        answers = json.loads((case / "answers.json").read_text())
        first = subprocess.run(["git", "ls-tree", "-r", "--name-only", "HEAD"], cwd=case / "fernway", capture_output=True, text=True).stdout.split()
        r["checks"] = {"finished": r["checks"]["finished"], **long_tasks.CHECKS[r["task"]](
            case / "fernway", answers or [""], known_of(case, first, (r.get("init") or {}).get("session_id", "none")))}
        r["failed"] = [k for k, v in r["checks"].items() if not v]
        r["passed"] = not r["failed"]
        price(r, raw["main"])
        r["behaviour"] = behaviour(r["task"], (r.get("init") or {}).get("session_id", "none"))
        path.write_text(json.dumps(r, indent=1))
    show(out)


def row_of(r):
    return (f"{r['task']} {r['variant']:<14}{r['number']} {'PASS' if r['passed'] else 'FAIL'} cost {r['cost']:>9,}  main {r['main']['cost']:>9,}/"
            f"{r['main']['calls']:>3} calls/{r['main']['context']:>7,} ctx (first {r['main']['first']:,})  sub {r['sub']['cost']:>9,}/{r['sub']['calls']:>3} calls/"
            f"{r['sub']['context']:>7,} ctx x{r['subagents']}  compactions {r['compactions']}  {r['seconds']} s  {r['ended'] or ''} {r['failed'] or ''}")


def show(out):
    rows = [json.loads(p.read_text()) for p in sorted(out.glob("[LF]*/report.json"))]
    groups = {}
    for r in rows:
        print(row_of(r))
        how = r.get("behaviour") or {}
        if how.get("of") or how.get("asked_yard"):
            print(f"     method followed {how['followed']}/{how['of']} {how['breaks']}  agents {how['agents']} starting at {r['sub_first']}  yard asked by {how['asked_yard']}"
                  f"  NEEDS_FULL {how['needs_full']}  hidden compaction cost {r['hidden']['cost']:,}")
        groups.setdefault((r["task"], r["variant"]), []).append(r)

    def mean(group, pick):
        return sum(pick(r) for r in group) / len(group)

    print("\ntask variant        passed  method  cost reads x0.1        cost reads x1       main calls     all calls  output   seconds   (failed runs count too)")
    for (task, name), group in groups.items():
        plain = groups.get((task, "plain"), group)

        def against(pick):
            return f"{mean(group, pick):>10,.0f} ({100 * (mean(group, pick) / mean(plain, pick) - 1):+5.1f}%)"

        calls = mean(group, lambda r: r["main"]["calls"])
        more = " MORE CALLS" if calls > mean(plain, lambda r: r["main"]["calls"]) else ""
        how = [r.get("behaviour") or {} for r in group]
        print(f"{task}   {name:<15}{sum(r['passed'] for r in group)}/{len(group)}   {sum(h.get('followed', 0) for h in how)}/{sum(h.get('of', 0) for h in how)}"
              f"  {against(lambda r: r['cost'])}  {against(lambda r: r['cost_full'])}  {calls:>5.1f}{more}  {mean(group, lambda r: r['main']['calls'] + r['sub']['calls']):>5.1f}"
              f"  {mean(group, lambda r: r['main']['output'] + r['sub']['output'] + r['hidden']['output']):>8,.0f}  {mean(group, lambda r: r['seconds']):>5.0f}")


def main(args):
    out = HERE.parents[1] / "target/bench-long"
    if "--out" in args:
        at = args.index("--out")
        out = Path(args[at + 1])
        del args[at:at + 2]
    out = out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if args[0] == "hash":
        return print(config_hash())
    if args[0] == "recheck":
        return recheck(out)
    if args[0] == "report":
        return show(out)
    if args[0] == "compare":
        jobs = [(task, variant, n) for task in ("L1", "L2", "L3") for n in range(int(args[-1])) for variant in args[1:-1]]
    elif args[0] == "round":
        jobs = [(task, variant, n) for part in args[1:] for task, variant, count in [part.split(":")] for n in range(int(count))]
    else:
        jobs = [(args[0], args[1], n) for n in range(int(args[2]))]
    stop, lock, taken = threading.Event(), threading.Lock(), set()

    def work(job):
        if stop.is_set():
            return print(job, "not started: usage limit")
        task, variant, _ = job
        name = json.loads(Path(variant).read_text()).get("name") or Path(variant).stem
        with lock:  # the next free number, so that a second call never writes over the first
            number = next(i for i in range(1, 1000) if (task, name, i) not in taken and not (out / f"{task}-{name}-{i}").exists())
            taken.add((task, name, number))
        try:
            if one(task, variant, number, out):
                stop.set()
        except Exception as error:  # one broken case must not stop the others
            print(job, "broken:", repr(error), flush=True)

    with ThreadPoolExecutor(len(jobs) if args[0] == "round" else 4) as pool:
        list(pool.map(work, jobs))
    show(out)


if __name__ == "__main__":
    main(sys.argv[1:])
