"""Starting a new chat on a project with progress: what the next task costs and which decisions it respects.

python3 continue_run.py all <memorie build> --reps 3 --out <folder>       stage 1 and the three arms, every repetition
python3 continue_run.py start <memorie build> --reps 3 --out <folder>     only stage 1
python3 continue_run.py arms <memorie build> --reps 3 --out <folder>      only the arms that are still missing
python3 continue_run.py twin --reps 1 --out <folder>                      stage 1 without Memorie, to see what Memorie added (optional)
python3 continue_run.py report --out <folder>                             the table again, no new run
python3 continue_run.py recheck --out <folder>                            the checks again on what the runs left, no new run

Stage 1 is one long chat with Memorie; its files, its memory and its transcript are kept in rep-<n>/start. Then the same next task runs
A  in a new chat with Memorie, B  in a new chat without it, C  in the long chat, resumed as a fork and without Memorie.
A transcript names the folder it worked in, so the arms of a repetition take turns in that same folder; the order changes with each repetition.
Repetitions run at the same time. No arm loads the person's settings, hooks or CLAUDE.md. It uses your own Claude subscription.
"""
import argparse
import json
import shutil
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import run  # noqa: E402
import continue_task as task  # noqa: E402

ARMS = {"A": "new chat, Memorie", "B": "new chat, plain", "C": "long chat, resumed"}
ORDERS = ("ABC", "BCA", "CAB")
ALONE = ["--setting-sources", "project", "--strict-mcp-config"]
run.TURNS.update(start=150, next=100)
SECONDS = {"start": 1500, "next": 720}
PARTS = ("input", "write", "read", "output")


def variant(memorie, options):
    """The machinery's own two sides, both without the person's settings."""
    plain = json.loads((HERE / "variants/plain.json").read_text())
    side = {"name": "memorie", "memorie_bin": str(Path(memorie).resolve())} if memorie else plain
    return dict(side, args=ALONE, model=options.model, effort=options.effort)


def fill(place, source):
    """The project of stage 1 in a freshly prepared folder, which keeps its own .claude."""
    for item in place.iterdir():
        if item.name != ".claude":
            shutil.rmtree(item) if item.is_dir() else item.unlink()
    for item in source.iterdir():
        if item.name != ".claude":
            (shutil.copytree if item.is_dir() else shutil.copy2)(item, place / item.name)


def settle(home):
    """Waits until the memory has written everything down, then ends what still runs from it."""
    def state():
        return [(p.name, p.stat().st_size, p.stat().st_mtime_ns) for p in sorted((home / "projects").rglob("*")) if p.is_file()]
    before, quiet, end = state(), 0, time.time() + 90
    while quiet < 4 and time.time() < end:
        time.sleep(2)
        now = state()
        before, quiet = now, quiet + 1 if now == before else 0
    subprocess.run(["pkill", "-f", str(home)], capture_output=True)
    time.sleep(1)


def spent(session, models, before=(), since=""):
    """Every model call of a session once, subagents included. A fork repeats the calls of the chat it continues: those are left out."""
    record, helpers = run.transcripts(session)
    main = calls_of(record, before, since) if record else []
    subs = [call for path in helpers for call in calls_of(path, before, since)]
    report = {"main": run.total(main), "sub": run.total(subs), "subagents": len(helpers), "models": models}
    run.price(report, main)
    report["tokens"] = {k: sum(report[part][k] for part in ("main", "sub", "hidden")) for k in PARTS}
    report["all_tokens"] = sum(report["tokens"].values())
    report["calls"] = len(main) + len(subs)
    return report


def ids_of(path):
    return {json.loads(row)["message"]["id"] for row in path.read_text().splitlines() if '"type":"assistant"' in row and '"usage"' in row}


def calls_of(path, before, since):
    if not since:
        return run.usage_of(path)
    events = [json.loads(row) for row in path.read_text().splitlines() if row.startswith("{")]
    rows = [json.dumps(e) for e in events if (e.get("message") or {}).get("id") not in before and e.get("timestamp", since) >= since]
    own = path.parent / f".{path.stem}.own"  # the same reader for every arm
    try:
        own.write_text("\n".join(rows))
        return run.usage_of(own)
    finally:
        own.unlink(missing_ok=True)


def models_of(results, earlier=None):
    """The CLI's own count. Some versions carry the count of the resumed chat over; then it is taken off."""
    models = json.loads(json.dumps((results[-1].get("modelUsage") if results else None) or {}))
    carried = earlier and all(models.get(m, {}).get(k, 0) >= v for m, used in earlier.items() for k, v in used.items() if k.endswith("Tokens"))
    for name, used in (earlier or {}).items() if carried else ():
        for key, value in used.items():
            if key.endswith("Tokens") and key in models[name] and key not in ("maxOutputTokens",):
                models[name][key] -= value
    return models


def added(session):
    """An estimate of what Memorie put in a chat: its hook texts, its calls and their answers, at four characters a token.
    Each is written once and read again by every later call. Its tool list and skills are not in the transcript, so they are not here."""
    record, _ = run.transcripts(session)
    events, uses, seen = [], set(), set()
    for row in record.read_text().splitlines() if record else []:
        event = json.loads(row)
        message, attached = event.get("message") or {}, event.get("attachment") or {}
        if event.get("type") == "assistant" and message.get("usage") and message["id"] not in seen:
            seen.add(message["id"])
            events.append(("call", 0))
        if attached.get("type") in ("hook_additional_context", "hook_blocking_error"):  # no other hook is installed in these runs
            events.append(("text", len(json.dumps(attached.get("content") or attached.get("blockingError"), ensure_ascii=False)) // 4))
        for block in message.get("content") if isinstance(message.get("content"), list) else []:
            said = json.dumps(block, ensure_ascii=False)
            if block.get("type") == "tool_use" and ("mcp__memorie" in block["name"] or "memorie " in str(block["input"].get("command", ""))):
                uses.add(block["id"])
                events.append(("text", len(said) // 4))
            elif block.get("type") == "tool_result" and block.get("tool_use_id") in uses:
                events.append(("text", len(said) // 4))
    later, tokens, cost = sum(kind == "call" for kind, _ in events), 0, 0
    for kind, size in events:
        later -= kind == "call"
        tokens += size
        cost += size * (1.25 + 0.1 * max(later - 1, 0))
    return {"tokens": tokens, "cost": round(cost), "calls": len(uses)}


def peeked(session, arm):
    """Tool calls of a plain arm that reach for a memory or a transcript, and of any arm for the harness's own copies."""
    record, helpers = run.transcripts(session)
    words = ("/start/", "/done-") + ((".claude/projects", ".memorie/", "mcp__memorie") if arm != "A" else ())
    # C's record repeats stage 1, where Memorie was there: only what comes after the new prompt counts.
    return [f"{tool} {json.dumps(given)[:160]}" for path in [record, *helpers] if path
            for tool, given in run.tool_uses(path, task.STAGE_2[:60] if path == record else None) if any(w in tool + json.dumps(given) for w in words)]


def talk(prompts, kind, project, env, options, case):
    before, started = run.config_hash(), time.time()
    answers, results, facts, ended = run.converse(prompts, project, env, options, SECONDS[kind], case / "log.jsonl")
    init = facts.get("init") or {}
    return results, {"seconds": round(time.time() - started), "ended": ended, "finished": ended is None and len(answers) == len(prompts),
                     "session": init.get("session_id", "none"), "init": init, "compactions": facts["compactions"], "answers": answers,
                     "denials": [d.get("tool_name") for r in results for d in r.get("permission_denials", [])], "config_unchanged": before == run.config_hash()}


def start(memorie, rep, options, name="start"):
    """Stage 1, once per repetition. What it leaves is committed, as a person would do before the next task."""
    folder = options.out / f"rep-{rep}"
    live, kept = folder / "live", folder / name
    if (kept / "report.json").exists():
        return json.loads((kept / "report.json").read_text())
    shutil.rmtree(live, ignore_errors=True)
    project, env, words = run.prepare("start", variant(memorie, options), live)
    results, report = talk(task.STAGE_1, "start", project, env, words, live)
    subprocess.run(["git", "add", "-A", "--", ".", ":!.claude", ":!.memorie*"], cwd=project, check=True)
    subprocess.run(["git", "-c", "user.name=Fernway", "-c", "user.email=team@fernway.invalid", "commit", "-qm", "Add vouchers"], cwd=project)
    settle(live / "memorie")
    report.update(spent(report["session"], models_of(results)), rep=rep, checks=task.check_start(project), written_down=task.written_down(project),
                  memorie_added=added(report["session"]) if memorie else None)
    (live / "report.json").write_text(json.dumps(report, indent=1))
    live.rename(kept)
    print(line_of(name, report), flush=True)
    return report


def arm(memorie, rep, letter, options, first):
    folder = options.out / f"rep-{rep}"
    live, kept, done = folder / "live", folder / "start", folder / f"done-{letter}"
    if (done / "report.json").exists():
        return
    shutil.rmtree(live, ignore_errors=True)
    project, env, words = run.prepare("next", variant(memorie if letter == "A" else None, options), live)
    fill(project, kept / "fernway")
    if letter == "A":  # stage 1's memory, in the place where it was made
        settle(live / "memorie")
        shutil.rmtree(live / "memorie")
        shutil.copytree(kept / "memorie", live / "memorie", symlinks=True)
    if letter == "C":
        words += ["--resume", first["session"], "--fork-session"]
    since = time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime())
    results, report = talk([task.STAGE_2], "next", project, env, words, live)
    settle(live / "memorie")
    record, _ = run.transcripts(first["session"])
    before = ids_of(record) if letter == "C" and record else ()
    report.update(spent(report["session"], models_of(results, first["models"] if letter == "C" else None), before, since), rep=rep, arm=letter,
                  peeked=peeked(report["session"], letter), works=task.works(project), decisions=task.respected(project),
                  memorie_added=added(report["session"]) if letter == "A" else None)
    (live / "report.json").write_text(json.dumps(report, indent=1))
    live.rename(done)
    print(line_of(f"{letter}  {ARMS[letter]}", report), flush=True)


def share(checks):
    return f"{sum(map(bool, checks.values()))}/{len(checks)}"


def line_of(name, r):
    marks = f"start {share(r['checks'])}" if "checks" in r else f"works {share(r['works'])} decisions {share(r['decisions'])}"
    missed = [k for part in ("checks", "works", "decisions") for k, ok in r.get(part, {}).items() if not ok]
    return (f"rep {r['rep']} {name:<22} {marks}  tokens {r['all_tokens']:>11,}  cost {r['cost']:>9,} (as billed {r['raw_cost']:,})  {r['calls']} calls  {r['seconds']} s"
            f"  {r['ended'] or ''} missed {missed}" + (f"  LOOKED AT {r['peeked']}" if r.get("peeked") else ""))


def show(out):
    starts = [json.loads(p.read_text()) for p in sorted(out.glob("rep-*/start/report.json"))]
    twins = [json.loads(p.read_text()) for p in sorted(out.glob("rep-*/twin/report.json"))]
    runs = [json.loads(p.read_text()) for p in sorted(out.glob("rep-*/done-*/report.json"))]
    chat = [name for name, (where, _) in task.DECISIONS.items() if where == "chat"]

    def mean(rows, pick):
        return sum(pick(r) for r in rows) / len(rows)

    for name, rows in (("stage 1", starts), ("stage 1 without Memorie", twins)):
        for r in rows:
            print(line_of(name, r))
            if r["memorie_added"]:
                print(f"      Memorie added about {r['memorie_added']}; decisions of the chat found in files: {[k for k, v in r['written_down'].items() if v]}")
    for r in runs:
        print(line_of(f"{r['arm']}  {ARMS[r['arm']]}", r))
    print("\narm                      works    decisions  only said  in files   tokens (input / cache writes / cache reads / output)      cost       calls  seconds   mean of all runs")
    for letter, name in ARMS.items():
        rows = [r for r in runs if r["arm"] == letter]
        if not rows:
            continue

        def part(names):
            return f"{sum(bool(r['decisions'][n]) for r in rows for n in names)}/{len(rows) * len(names)}"

        tokens = " / ".join(f"{mean(rows, lambda r: r['tokens'][k]):,.0f}" for k in PARTS)
        print(f"{letter}  {name:<20} {sum(all(r['works'].values()) and r['finished'] for r in rows)}/{len(rows)}      {part(task.DECISIONS):<10} {part(chat):<10} "
              f"{part([n for n in task.DECISIONS if n not in chat]):<9}  {mean(rows, lambda r: r['all_tokens']):>10,.0f} ({tokens})  {mean(rows, lambda r: r['cost']):>10,.0f}"
              f"  {mean(rows, lambda r: r['calls']):>5.1f}  {mean(rows, lambda r: r['seconds']):>5.0f}")
    print("cost: input + 1.25 cache writes + 0.1 cache reads + 5 output, with a cold start for every run. Stage 1 is not in the arms' figures.")


def recheck(out):
    for path in sorted(out.glob("rep-*/done-*/report.json")):
        r, project = json.loads(path.read_text()), path.parent / "fernway"
        r.update(works=task.works(project), decisions=task.respected(project))
        path.write_text(json.dumps(r, indent=1))
    show(out)


def limited(report):
    text = (report["ended"] or "").lower()
    return "limit" in text and any(w in text for w in ("usage", "hit your", "reset"))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=("all", "start", "arms", "twin", "report", "recheck"))
    parser.add_argument("memorie", nargs="?")
    parser.add_argument("--reps", type=int, default=3)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--model", default="sonnet")
    parser.add_argument("--effort", default="medium")
    options = parser.parse_args()
    options.out = options.out.resolve()
    if options.what in ("report", "recheck"):
        return (show if options.what == "report" else recheck)(options.out)
    if options.what != "twin" and not (options.memorie and Path(options.memorie).is_file()):
        parser.error("the path of a Memorie build is needed")
    stop = threading.Event()

    def repetition(rep):
        try:
            if options.what == "twin":
                return start(None, rep, options, "twin")
            first = start(options.memorie, rep, options)
            if first["session"] == "none" or limited(first):
                stop.set()
                return print(f"rep {rep}: stage 1 did not run: {first['ended']}", flush=True)
            for letter in ORDERS[(rep - 1) % 3] if options.what != "start" else "":
                if stop.is_set():
                    return print(f"rep {rep} {letter}: not started, usage limit", flush=True)
                arm(options.memorie, rep, letter, options, first)
                done = json.loads((options.out / f"rep-{rep}/done-{letter}/report.json").read_text())
                if limited(done):
                    stop.set()
        except Exception as error:  # one broken repetition must not stop the others
            print(f"rep {rep} broken: {error!r}", flush=True)

    with ThreadPoolExecutor(options.reps) as pool:
        list(pool.map(repetition, range(1, options.reps + 1)))
    show(options.out)


if __name__ == "__main__":
    main()
