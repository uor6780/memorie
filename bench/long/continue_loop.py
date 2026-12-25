"""The development loop of "carry on": records the earlier chats once and gives them to any build, so a new build costs only the next task.

python3 continue_loop.py record <scenario> --out <folder>                   the earlier chats, without Memorie; every hook call is kept
python3 continue_loop.py try <scenario> plain|<memorie build> --runs 3 --name <label> --out <folder>
python3 continue_loop.py replay <scenario> <memorie build> --out <folder>   only the replay, no model: prints what the new chat would get
python3 continue_loop.py report --out <folder>

A replay installs the build in a fresh copy, puts the files back as they were at each moment and calls the hooks that this build installs
with what Claude Code sent then. The transcript has at each call the length it had. What it leaves out: the agent of the recorded chats had no
Memorie, so it saved nothing by itself and Memorie changed nothing in how it worked. These are development runs, not a result to publish.
"""
import argparse
import fcntl
import json
import os
import re
import shutil
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
EVENTS = ("SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PostToolUseFailure", "Stop", "SubagentStart", "SubagentStop", "PreCompact", "SessionEnd")


def store(folder, project, *words, **more):
    env = dict(os.environ, GIT_DIR=str(folder / "files.git"), GIT_WORK_TREE=str(project), GIT_INDEX_FILE=str(folder / "files.index"))
    return subprocess.run(["git", *words], cwd=project, env=env, capture_output=True, check=True, **more).stdout


def snapshot(folder, project):
    store(folder, project, "add", "-A", "--", ".", ":!.claude", ":!.memorie*", ":(exclude,glob)**/__pycache__/**")
    return store(folder, project, "write-tree").decode().strip()


def keep(folder, project):
    """Runs as the only hook of a recorded chat: one line with the call, the state of the files and the length of the transcript."""
    given = json.load(sys.stdin)
    with (folder / "lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        path = Path(given.get("transcript_path") or "/nowhere")
        row = {"at": time.time(), "tree": snapshot(folder, project), "size": path.stat().st_size if path.exists() else 0, "given": given}
        with (folder / "hooks.jsonl").open("a") as file:
            file.write(json.dumps(row) + "\n")


if len(sys.argv) > 1 and sys.argv[1] == "keep":  # before the heavy imports
    keep(Path(sys.argv[2]), Path(sys.argv[3]))
    sys.exit()

import continue_more as more  # noqa: E402
import continue_run as arms  # noqa: E402
import continue_task as vouchers  # noqa: E402
from continue_run import run  # noqa: E402

SCENARIOS = {
    "vouchers": {"chats": [vouchers.STAGE_1], "next": vouchers.STAGE_2, "commit": True, "start": vouchers.check_start,
                 "works": lambda p, s: vouchers.works(p), "kept": lambda p, s: vouchers.respected(p)},
    "exports": {"chats": more.EXPORTS, "next": "carry on", "commit": False,
                "start": lambda p: {n: more.runs(p, c) for n, c in more.EXPORTS_START.items()} | {"its tests pass": more.suite(p)},
                "works": more.exports_works, "kept": more.exports_kept},
    "ferry": {"chats": more.FERRY, "next": more.FERRY_NEXT, "commit": True, "start": more.ferry_start,
              "works": more.ferry_works, "kept": more.ferry_kept, "plant": more.ferry_plant},
    "tiny": {"chats": more.TINY, "next": more.TINY_NEXT, "commit": True, "start": more.tiny_start, "works": more.tiny_works, "kept": more.tiny_kept, "plant": more.tiny_plant},
    "aside": {"like": "vouchers", "next": more.ASIDE_NEXT, "works": more.aside_works, "kept": more.aside_kept},  # the recorded chats of vouchers
}
for name, scenario in SCENARIOS.items():
    run.TURNS[name] = 150
    if "plant" in scenario:
        run.long_tasks.PLANT[name] = scenario["plant"]


def git(project, *words):
    return subprocess.run(["git", "-c", "user.name=Fernway", "-c", "user.email=team@fernway.invalid", *words], cwd=project, capture_output=True, text=True)


def record(name, options):
    scenario, kept = SCENARIOS[name], options.out / name / "recorded"
    if (kept / "report.json").exists():
        return
    shutil.rmtree(kept, ignore_errors=True)
    project, env, words = run.prepare(name, arms.variant(None, options), kept)
    folder = kept / "record"
    folder.mkdir()
    subprocess.run(["git", "init", "-q", "--bare", str(folder / "files.git")], check=True)
    first = snapshot(folder, project)
    file = kept / "settings.json"
    settings = json.loads(file.read_text())
    command = f"'{sys.executable}' -B '{HERE / 'continue_loop.py'}' keep '{folder}' '{project}'"
    settings["hooks"] = {event: [{"matcher": "", "hooks": [{"type": "command", "command": command}]}] for event in EVENTS}
    file.write_text(json.dumps(settings, indent=1))
    reports = []
    for number, chat in enumerate(scenario["chats"], 1):
        case = kept / f"chat-{number}"
        case.mkdir()
        results, report = arms.talk(chat, "start", project, env, words, case)
        report.update(arms.spent(report["session"], arms.models_of(results)))
        transcript, _ = run.transcripts(report["session"])
        shutil.copy2(transcript, folder / f"{report['session']}.jsonl")
        reports.append(report)
        print(name, "chat", number, report["seconds"], "s", f"{report['all_tokens']:,} tokens", report["ended"] or "", flush=True)
    if scenario["commit"]:
        git(project, "add", "-A", "--", ".", ":!.claude")
        git(project, "commit", "-qm", "Work of the last days")
    checks = scenario["start"](project)
    (kept / "report.json").write_text(json.dumps({"chats": reports, "checks": checks, "first": first, "last": snapshot(folder, project)}, indent=1))
    print(name, "recorded; start", checks, flush=True)


def move_files(folder, project, old, new):
    if old == new:
        return
    rows = store(folder, project, "diff-tree", "-r", "-z", "--name-status", "--no-renames", old, new).decode().split("\0")
    for state, name in zip(rows[::2], rows[1::2]):
        path = project / name
        if state == "D":
            path.unlink(missing_ok=True)
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(store(folder, project, "cat-file", "blob", f"{new}:{name}"))


def wanted(matcher, given):
    word = given.get("tool_name") or given.get("source") or given.get("trigger") or given.get("reason") or ""
    return not matcher or matcher == "*" or re.fullmatch(matcher, word) is not None


def replay(kept, case, project, env):
    """The recorded chats, hook call by hook call, into the build that `case` has."""
    folder, about = kept / "record", json.loads((kept / "report.json").read_text())
    copy = case / "record"  # its own index, so that runs side by side do not meet
    copy.mkdir()
    (copy / "files.git").symlink_to(folder / "files.git")
    hooks = json.loads((case / "settings.json").read_text()).get("hooks", {})
    # The folder has another name here: in the calls, in the transcripts and in the folder name of the transcripts.
    slug = lambda path: re.sub(r"[^A-Za-z0-9]", "-", str(path))  # noqa: E731
    swap = lambda text: text.replace(str(kept / "fernway"), str(project)).replace(slug(kept / "fernway"), slug(project)).replace(str(kept), str(case))  # noqa: E731
    places, now, answers, slow = {}, about["first"], [], []
    for row in map(json.loads, (folder / "hooks.jsonl").read_text().splitlines()):
        move_files(copy, project, now, row["tree"])
        now, given = row["tree"], row["given"]
        session = given["session_id"]
        path = case / "transcripts" / slug(project) / f"{session}.jsonl"
        path.parent.mkdir(parents=True, exist_ok=True)
        whole = places.setdefault(session, (folder / f"{session}.jsonl").read_bytes())
        path.write_text(swap(whole[:row["size"]].decode(errors="ignore")))
        real = given.get("transcript_path")
        text = swap(json.dumps(dict(given, transcript_path=str(path)) if real else given))
        for group in hooks.get(given["hook_event_name"], []):
            for hook in group["hooks"] if wanted(group.get("matcher"), given) else ():
                began = time.time()
                done = subprocess.run(["/bin/sh", "-c", hook["command"]], input=text, cwd=project, env=dict(env, CLAUDE_PROJECT_DIR=str(project)), capture_output=True, text=True)
                slow.append((round(1000 * (time.time() - began)), given["hook_event_name"]))
                if done.returncode or done.stdout.strip() not in ("", "{}"):
                    answers.append({"event": given["hook_event_name"], "code": done.returncode, "out": done.stdout, "err": done.stderr[-500:]})
    move_files(copy, project, now, about["last"])
    shutil.rmtree(project / ".git")
    shutil.copytree(kept / "fernway/.git", project / ".git")
    arms.settle(case / "memorie")
    (case / "replay.json").write_text(json.dumps({"answers": answers, "slowest_ms": sorted(slow)[-5:], "calls": len(slow)}, indent=1))
    return slow


def recorded(name, options):
    return options.out / SCENARIOS[name].get("like", name) / "recorded"


def ready(name, memorie, case, options):
    """A fresh copy where the earlier chats have happened."""
    kept = recorded(name, options)
    shutil.rmtree(case, ignore_errors=True)
    project, env, words = run.prepare(name, arms.variant(memorie, options), case)
    if memorie:
        replay(kept, case, project, env)
    else:
        arms.fill(project, kept / "fernway")
    return project, env, words


def what_it_gets(name, case, project, env):
    """The hook answers at the start of a new chat and with its first prompt."""
    hooks = json.loads((case / "settings.json").read_text()).get("hooks", {})
    base = {"session_id": "00000000-0000-4000-8000-000000000001", "transcript_path": str(case / "transcripts/new.jsonl"), "cwd": str(project), "permission_mode": "default"}
    out = []
    for given in (dict(base, hook_event_name="SessionStart", source="startup"), dict(base, hook_event_name="UserPromptSubmit", prompt=SCENARIOS[name]["next"])):
        for group in hooks.get(given["hook_event_name"], []):
            for hook in group["hooks"] if wanted(group.get("matcher"), given) else ():
                began = time.time()
                done = subprocess.run(["/bin/sh", "-c", hook["command"]], input=json.dumps(given), cwd=project, env=env, capture_output=True, text=True)
                try:
                    said = json.loads(done.stdout or "{}").get("hookSpecificOutput", {}).get("additionalContext", "")
                except ValueError:
                    said = done.stdout
                out.append(f"--- {given['hook_event_name']}: {round(1000 * (time.time() - began))} ms, {len(said)} characters {done.stderr[-300:]}\n{said}")
    return "\n".join(out)


def trace(session):
    """One line per tool call, with the context its model call had."""
    record_, helpers = run.transcripts(session)
    out = []
    for path in [record_, *helpers] if record_ else []:
        seen = set()
        for row in path.read_text().splitlines():
            event = json.loads(row)
            message = event.get("message") or {}
            if event.get("type") != "assistant" or not message.get("usage"):
                continue
            if message["id"] not in seen:
                seen.add(message["id"])
                used = message["usage"]
                out.append(f"call {len(seen)}  context {sum(used.get(k) or 0 for k in ('input_tokens', 'cache_creation_input_tokens', 'cache_read_input_tokens')):,}")
            out += [f"    {b['name']} {json.dumps(b['input'], ensure_ascii=False)[:400]}" for b in message["content"] if b.get("type") == "tool_use"]
    return "\n".join(out)


@contextmanager
def turn(out):
    """At most three chats at once, also when the loop is started several times."""
    while True:
        for number in range(3):
            with (out / f"turn-{number}").open("w") as lock:
                try:
                    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                except OSError:
                    continue
                yield
                return
        time.sleep(1)


def attempt(name, memorie, label, number, options):
    scenario, folder = SCENARIOS[name], options.out / name / f"{label}-{number}"
    if (folder / "report.json").exists():
        return
    project, env, words = ready(name, memorie, folder, options)
    with turn(options.out):
        results, report = arms.talk([scenario["next"]], "next", project, env, words, folder)
    start = recorded(name, options) / "fernway"
    report.update(arms.spent(report["session"], arms.models_of(results)), scenario=name, label=label, number=number, works=scenario["works"](project, start),
                  decisions=scenario["kept"](project, start), memorie_added=arms.added(report["session"]) if memorie else None)
    (folder / "trace.txt").write_text(trace(report["session"]) + "\n\n" + (report["answers"] or [""])[-1])
    (folder / "report.json").write_text(json.dumps(report, indent=1))
    print(line(report), flush=True)


def line(r):
    missed = [k for part in ("works", "decisions") for k, ok in r[part].items() if not ok]
    return (f"{r['scenario']:<9}{r['label']:<9}{r['number']}  works {arms.share(r['works'])}  decisions {arms.share(r['decisions'])}  {r['all_tokens']:>9,} tokens  cost {r['cost']:>8,}"
            f"  {r['calls']:>2} calls  {r['seconds']:>3} s  {r['ended'] or ''} missed {missed}")


def show(out):
    groups = {}
    for path in sorted(out.glob("*/*/report.json")):
        r = json.loads(path.read_text())
        if "label" in r:
            groups.setdefault((r["scenario"], r["label"]), []).append(r)
    for rows in groups.values():
        print("\n".join(line(r) for r in rows))
    print("\nscenario build     runs  works   decisions  tokens: mean (least to most)        calls  against plain   (development runs)")
    for (name, label), rows in groups.items():
        tokens = [r["all_tokens"] for r in rows]
        plain = [r["all_tokens"] for r in groups.get((name, "plain"), [])]
        ratio = f"{100 * (sum(tokens) / len(tokens) / (sum(plain) / len(plain)) - 1):+.0f}%" if plain else "-"
        good = lambda part: f"{sum(bool(v) for r in rows for v in r[part].values())}/{sum(len(r[part]) for r in rows)}"  # noqa: E731
        print(f"{name:<9}{label:<10}{len(rows)}     {good('works'):<7} {good('decisions'):<9}  {sum(tokens) / len(tokens):>9,.0f} ({min(tokens):,} to {max(tokens):,})  "
              f"{sum(r['calls'] for r in rows) / len(rows):>5.1f}  {ratio}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=("record", "try", "replay", "report"))
    parser.add_argument("scenario", nargs="?", choices=tuple(SCENARIOS))
    parser.add_argument("build", nargs="?")
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--name")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--model", default="claude-sonnet-5-5")
    parser.add_argument("--effort", default="medium")
    options = parser.parse_args()
    options.out = options.out.resolve()
    if options.what == "report":
        return show(options.out)
    if options.what == "record":
        return record(options.scenario, options)
    memorie = None if options.build == "plain" else options.build
    label = options.name or ("plain" if not memorie else Path(memorie).parent.name)
    if options.what == "replay":
        case = options.out / options.scenario / f"replay-{label}"
        project, env, _ = ready(options.scenario, memorie, case, options)
        text = what_it_gets(options.scenario, case, project, env)
        (case / "gets.txt").write_text(text)
        return print(text)
    with ThreadPoolExecutor(3) as pool:
        for done in [pool.submit(attempt, options.scenario, memorie, label, n, options) for n in range(1, options.runs + 1)]:
            try:
                done.result()
            except Exception as error:  # one broken run must not stop the others
                print("broken:", repr(error), flush=True)
    show(options.out)


if __name__ == "__main__":
    main()
