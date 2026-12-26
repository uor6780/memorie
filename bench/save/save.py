"""Real Claude chats that say whether a build of Memorie saves tokens without losing quality.

python3 save.py run --out <folder> --side plain --side old=<memorie> --side new=<memorie> [--only long,helpers,repair] [--model sonnet] [--reps 3] [--jobs 6]
python3 save.py report --out <folder>        the tables again, no new chat
python3 save.py recheck --out <folder>       the checks and counts again on what the chats left, no new chat
python3 test_jobs.py                         the checks on an untouched project and on a right answer, no chat

A second `run` in the same folder adds runs; none is ever replaced. Runs start in the order side, side, side, so the sides share the same minutes.
Each run has a throwaway home, and the project is inside it. A build puts itself there with its own `install claude`; what it wrote is given to `claude -p`.
The person's settings, hooks, skills, connectors and CLAUDE.md are not loaded on any side. Chats use their own sign-in, through the CLI.
All sides have the same four made-up connectors, as a real setup has some. The long chat has the same window for compaction on every side.
"""
import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import jobs as work  # noqa: E402
sys.path.insert(0, str(HERE.parent / "long"))  # its run.py, not bench/run.py
import run as long_run  # noqa: E402  how a chat is held and counted
import continue_run  # noqa: E402

MODELS = {"haiku": "claude-haiku-5-5", "sonnet": "claude-sonnet-5-5"}
SECONDS = {"long": 1500, "helpers": 900, "repair": 700}
WINDOW = {"long": 100_000}  # the smallest that Claude Code accepts: it compacts near 67,000 tokens
REAL = Path.home()
# Against new input = 1, from the provider's price list in December 2026. Each call counts by the write kind it reports.
WRITE_5M, WRITE_1H, OUTPUT, READ = 1.25, 2.0, 5, {"haiku": 0.1, "sonnet": 0.05}
KINDS = ("input", "write_5m", "write_1h", "read", "output")


def calls_of(path):
    """One row per model call. A message is written several times, so its largest figures count."""
    calls = {}
    for row in path.read_text().splitlines():
        event = json.loads(row) if row.startswith("{") else {}
        message = event.get("message") or {}
        usage = message.get("usage")
        if event.get("type") != "assistant" or not usage or message.get("model") == "<synthetic>":
            continue
        kinds = usage.get("cache_creation") or {}
        hour = kinds.get("ephemeral_1h_input_tokens") or 0
        now = {"input": usage.get("input_tokens") or 0, "write_1h": hour, "write_5m": (usage.get("cache_creation_input_tokens") or 0) - hour,
               "read": usage.get("cache_read_input_tokens") or 0, "output": usage.get("output_tokens") or 0}
        call = calls.setdefault(message["id"], dict.fromkeys(KINDS, 0))
        call.update({k: max(call[k], now[k]) for k in KINDS})
    return list(calls.values())


def summed(calls):
    return {k: sum(c[k] for c in calls) for k in KINDS}


def context(call):
    return sum(call[k] for k in KINDS if k != "output")


def priced(use, model):
    return use["input"] + WRITE_5M * use["write_5m"] + WRITE_1H * use["write_1h"] + READ[model] * use["read"] + OUTPUT * use["output"]


def spent(main, helpers, models, model):
    """Tokens and price of a run: the main chat, its subagents, and what only the CLI counts, such as the call that writes the summary at a compaction."""
    shown = summed(main + helpers)
    write = "write_1h" if summed(main)["write_1h"] else "write_5m"
    told = {key: sum((m.get(name) or 0) for m in (models or {}).values()) for key, name in
            (("input", "inputTokens"), ("read", "cacheReadInputTokens"), ("output", "outputTokens"), ("write", "cacheCreationInputTokens"))}
    hidden = dict.fromkeys(KINDS, 0)
    hidden.update({k: max(told[k] - shown[k], 0) for k in ("input", "read", "output")})
    hidden[write] = max(told["write"] - shown["write_5m"] - shown["write_1h"], 0)
    parts = {k: shown[k] + hidden[k] for k in KINDS}
    # What the first call read was left in the provider's cache by the run before. That is luck of the order, so every run pays its own start.
    start = main[0]["read"] * ((WRITE_1H if write == "write_1h" else WRITE_5M) - READ[model]) if main else 0
    return parts, round(priced(parts, model) + start), hidden


def prepare(task, build, case, model):
    home = case / "home"
    project, memory = home / "Projects/fernway", home / ".memorie"
    (home / ".claude").mkdir(parents=True)
    project.mkdir(parents=True)
    work.plant(task, project)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "MEMORIE", "ANTHROPIC", "MCP_"))}
    env.update(PYTHONDONTWRITEBYTECODE="1", DISABLE_AUTOUPDATER="1", CLAUDE_CODE_DISABLE_AUTO_MEMORY="1", MCP_TIMEOUT="30000")
    servers = {name: {"command": sys.executable, "args": [str(HERE.parent / "long/server.py"), name]} for name in long_run.SERVERS}
    settings, window = {}, WINDOW.get(task)
    if build:
        (home / ".claude.json").write_text(json.dumps({"mcpServers": {n: servers[n] for n in servers if n != "workbench"}}))
        own = dict(env, HOME=str(home), MEMORIE_HOME=str(memory))
        done = subprocess.run([str(build), "install", "claude", *(["--window", str(window)] if window else [])], cwd=home, env=own, capture_output=True, text=True)
        (case / "install.txt").write_text(done.stdout + done.stderr)
        done.check_returncode()
        subprocess.run([str(build), "update", "--off"], cwd=home, env=own, capture_output=True, check=True)  # the build under test stays
        settings = json.loads((home / ".claude/settings.json").read_text())
        for groups in settings.get("hooks", {}).values():
            for hook in (hook for group in groups for hook in group["hooks"]):
                hook["command"] = f"HOME='{home}' MEMORIE_HOME='{memory}' " + hook["command"]
        servers["memorie"] = json.loads((home / ".claude.json").read_text())["mcpServers"]["memorie"]
        servers["memorie"].setdefault("env", {}).update(HOME=str(home), MEMORIE_HOME=str(memory))
        for part in ("skills", "agents"):  # read from the project, because the person's own folder is not loaded
            if (home / ".claude" / part).exists():
                shutil.copytree(home / ".claude" / part, project / ".claude" / part)
        known = memory / "agents.json"
        if known.exists():
            known.write_text(known.read_text().replace(str(home / ".claude/agents"), str(project / ".claude/agents")))
    elif window:
        settings["autoCompactWindow"] = window
    for command in (["init", "-q"], ["add", "-A"], ["-c", "user.name=Fernway", "-c", "user.email=team@fernway.invalid", "commit", "-qm", "Start"]):
        subprocess.run(["git", *command], cwd=project, check=True)
    if build:
        subprocess.run([str(build), "open", str(project)], env=own, capture_output=True, check=True)
    private = [str(REAL / name) for name in (".claude/skills", ".claude/CLAUDE.md", ".claude/settings.json", ".claude.json", ".memorie", "Library/Application Support/memorie")]
    long_run.merged(settings, {
        "permissions": {"allow": [*long_run.ALLOW], "deny": [f"Edit(/{home}/.claude/**)", f"Edit(/{memory}/**)"]},
        "sandbox": {"enabled": True, "autoAllowBashIfSandboxed": True, "allowUnsandboxedCommands": False,
                    "filesystem": {"allowWrite": [str(memory)] if build else [], "denyRead": private}}})
    (case / "settings.json").write_text(json.dumps(settings, indent=1))
    (case / "mcp.json").write_text(json.dumps({"mcpServers": servers}))
    shell = case / "zsh"
    shell.mkdir()
    (shell / ".zshenv").write_text(f"export HOME='{home}'\n" + (f"export MEMORIE_HOME='{memory}' PATH=\"{memory}/bin:$PATH\"\n" if build else ""))
    env.update(ZDOTDIR=str(shell), SHELL="/bin/zsh", MEMORIE_HOME=long_run.NOWHERE)
    return project, env, ["--model", MODELS[model], "--effort", "medium", "--max-turns", "250", "--input-format", "stream-json", "--output-format", "stream-json",
                          "--verbose", "--settings", str(case / "settings.json"), "--mcp-config", str(case / "mcp.json"), "--permission-mode", "dontAsk",
                          *continue_run.ALONE]


def helpers_of(session):
    found = []
    for path in long_run.transcripts(session)[1]:
        meta, calls = path.with_suffix(".meta.json"), calls_of(path)
        sizes = [context(c) for c in calls] or [0]
        found.append({"type": json.loads(meta.read_text()).get("agentType") if meta.exists() else "?", "calls": len(calls), "first": sizes[0],
                      "largest": max(sizes), "tokens": sum(summed(calls).values())})
    return found


def counted(case, report):
    """Checks and counts from what the run left on disk."""
    left = json.loads((case / "left.json").read_text())
    session = left["session"]
    record, others = long_run.transcripts(session)
    main = calls_of(record) if record else []
    parts, price, hidden = spent(main, [c for path in others for c in calls_of(path)], left["models"], report["model"])
    sizes, helpers = [context(c) for c in main] or [0], helpers_of(session)
    checks = {"chat finished": left["ended"] is None and len(left["answers"]) == len(work.TASKS[report["task"]]),
              **work.check(report["task"], case / "home/Projects/fernway", left["answers"], len(helpers))}
    if (case / "home/.memorie").exists() and not any((case / "home/.memorie/projects").glob("*/memory.db")):
        checks["memorie took part"] = False  # named only when it fails, so that every side has the same number of checks
    report.update(checks=checks, failed=[k for k, ok in checks.items() if not ok], passed=sum(checks.values()), of=len(checks), calls=len(main) + sum(h["calls"] for h in helpers),
                  tokens=sum(parts.values()), parts=parts, hidden=hidden, price=price, usd=left["usd"], first=sizes[0], largest=max(sizes),
                  compactions=left["compactions"], helpers=helpers, seconds=left["seconds"], ended=left["ended"])
    (case / "report.json").write_text(json.dumps(report, indent=1))
    return report


def one(task, side, build, model, number, out):
    case = out / f"{task}-{side}-{number}"
    mark = long_run.config_hash()
    project, env, options = prepare(task, build, case, model)
    version = subprocess.run([str(build), "version"], capture_output=True, text=True, env=env).stdout.strip() if build else None
    started = time.time()
    answers, results, seen, ended = long_run.converse(work.TASKS[task], project, env, options, SECONDS[task], case / "log.jsonl")
    seconds = round(time.time() - started)
    if build:
        continue_run.settle(case / "home/.memorie")
    init = seen.get("init") or {}
    (case / "left.json").write_text(json.dumps({
        "session": init.get("session_id", "none"), "init": init, "answers": answers, "ended": ended, "seconds": seconds, "compactions": seen["compactions"],
        "models": results[-1].get("modelUsage") if results else None, "usd": results[-1].get("total_cost_usd") if results else None,
        "denials": [d.get("tool_name") for r in results for d in r.get("permission_denials", [])]}, indent=1))
    report = counted(case, {"task": task, "side": side, "number": number, "model": model, "build": version, "claude": init.get("claude_code_version"),
                            "started": round(started), "config_unchanged": mark == long_run.config_hash()})
    print(row_of(report), flush=True)
    text = (ended or "").lower()
    return "limit" in text and ("usage" in text or "hit your" in text or "reset" in text)


def kinds(report):
    names = [h["type"] for h in report["helpers"]]
    return ", ".join(f"{names.count(name)} {name}" for name in sorted(set(names))) or "-"


def row_of(r):
    return (f"{r['task']:<8}{r['side']:<6}{r['number']} {r['passed']}/{r['of']} calls {r['calls']:>3} tokens {r['tokens']:>10,} price {r['price']:>9,} usd {r['usd'] or 0:.2f} "
            f"{r['seconds']:>4} s compactions {r['compactions']} first {r['first']:,} largest {r['largest']:,} [{kinds(r)}] {r['ended'] or ''} {r['failed'] or ''}")


def compared(rows, base, key):
    """The change of the average, and whether it is larger than the spread (highest less lowest) of either side."""
    a, b = [r[key] or 0 for r in base], [r[key] or 0 for r in rows]
    gap = statistics.mean(b) - statistics.mean(a)
    spread = max(max(a) - min(a), max(b) - min(b))
    return 100 * gap / (statistics.mean(a) or 1), len(a) > 1 < len(b) and abs(gap) > spread


def show(out):
    rows = [json.loads(p.read_text()) for p in out.glob("*/report.json")]
    sides = [s for s in ("plain", "old", "new") if any(r["side"] == s for r in rows)]
    print("| Task | Side | Run | Checks | Calls | Tokens | Price | US$ | Time | Compactions | Subagents | Failed |\n" + "| --- " * 12 + "|")
    for task in work.TASKS:
        for r in sorted((r for r in rows if r["task"] == task), key=lambda r: (sides.index(r["side"]), r["number"])):
            print(f"| {task} | {r['side']} | {r['number']} | {r['passed']}/{r['of']} | {r['calls']} | {r['tokens']:,} | {r['price']:,} | {r['usd'] or 0:.2f} | "
                  f"{r['seconds']} s | {r['compactions']} | {kinds(r)} | {'; '.join(r['failed']) or '-'}{' ENDED: ' + r['ended'][:60] if r['ended'] else ''} |")
    print("\n| Task | Side | Runs right | Checks | Tokens: average (lowest to highest) | Price | Calls | Time |\n" + "| --- " * 8 + "|")
    for task in work.TASKS:
        for side in sides:
            group = [r for r in rows if (r["task"], r["side"]) == (task, side)]
            if group:
                cells = [f"{statistics.mean(r[k] for r in group):,.0f} ({min(r[k] for r in group):,} to {max(r[k] for r in group):,})" for k in ("tokens", "price", "calls", "seconds")]
                print(f"| {task} | {side} | {sum(not r['failed'] for r in group)}/{len(group)} | {sum(r['passed'] for r in group)}/{sum(r['of'] for r in group)} | " + " | ".join(cells) + " |")
    print("\n| Task | Compared | Tokens | Price | US$ | Calls | Time |\n" + "| --- " * 7 + "|")
    for task in work.TASKS:
        for base, side in (("plain", "old"), ("plain", "new"), ("old", "new")):
            pair = [[r for r in rows if (r["task"], r["side"]) == (task, s)] for s in (base, side)]
            if all(pair):
                cells = ["{:+.0f}% {}".format(change, "real" if real else "within the spread") for change, real in (compared(pair[1], pair[0], k) for k in ("tokens", "price", "usd", "calls", "seconds"))]
                print(f"| {task} | {side} against {base} | " + " | ".join(cells) + " |")


def main():
    ask = argparse.ArgumentParser()
    ask.add_argument("what", choices=("run", "report", "recheck"))
    ask.add_argument("--out", type=Path, required=True)
    ask.add_argument("--side", action="append", default=[])
    ask.add_argument("--only", default=",".join(work.TASKS))
    ask.add_argument("--model", default="sonnet", choices=MODELS)
    ask.add_argument("--reps", type=int, default=3)
    ask.add_argument("--jobs", type=int, default=6)
    given = ask.parse_args()
    out = given.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if given.what == "recheck":
        for path in sorted(out.glob("*/report.json")):
            counted(path.parent, json.loads(path.read_text()))
    if given.what != "run":
        return show(out)
    sides = [(name, Path(build).resolve() if build else None) for name, _, build in (side.partition("=") for side in given.side)]
    waiting = [(task, name, build) for _ in range(given.reps) for task in given.only.split(",") for name, build in sides]
    stop, lock, taken = threading.Event(), threading.Lock(), set()

    def start(job):
        if stop.is_set():
            return print(job[:2], "not started: usage limit", flush=True)
        task, name, build = job
        with lock:
            number = next(n for n in range(1, 1000) if (task, name, n) not in taken and not (out / f"{task}-{name}-{n}").exists())
            taken.add((task, name, number))
        try:
            if one(task, name, build, given.model, number, out):
                stop.set()
        except Exception as error:  # one broken case must not stop the others
            print(job[:2], number, "broken:", repr(error), flush=True)

    with ThreadPoolExecutor(given.jobs) as pool:
        list(pool.map(start, waiting))
    show(out)


if __name__ == "__main__":
    main()
