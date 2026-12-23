"""Runs one task once in a private copy of the project and writes what it cost.

python3 run.py <work dir> <task A-D> <variant> <repetition>
Variants: plain (no Memorie), low (no Memorie, low compaction ceiling), and memorie and memlow, the same two with
Memorie, which need MEMORIE_BIN.
"""
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

import make_project
from tasks import CHECKS, TASKS

MODEL = "sonnet"
MAX_TURNS = 60
SECONDS = 420
# Compaction starts at this share of the smallest window Claude Code accepts, so that task D reaches it.
LOW = {"CLAUDE_CODE_AUTO_COMPACT_WINDOW": "100000", "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE": "50"}
TOOLS = "Read,Edit,Write,Bash,Grep,Glob"


def environment(home):
    """The caller's environment without any agent or Memorie setting. HOME stays, because the login needs it."""
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "MEMORIE", "ANTHROPIC", "MCP_"))}
    env.update(MEMORIE_HOME=str(home), PYTHONDONTWRITEBYTECODE="1", CLAUDE_CODE_DISABLE_AUTO_MEMORY="1", DISABLE_AUTOUPDATER="1",
               CLAUDE_CODE_DISABLE_BUNDLED_SKILLS="1")
    return env


def set_up_memorie(case, project, home, settings, servers):
    """Installs Memorie in a throwaway home and copies what it wrote into this run's own settings."""
    exe, fake = os.environ["MEMORIE_BIN"], case / "home"
    (fake / ".claude").mkdir(parents=True)
    env = dict(environment(home), HOME=str(fake))
    done = subprocess.run([exe, "install", "claude"], cwd=project, env=env, capture_output=True, text=True)
    (case / "install.txt").write_text(done.stdout + done.stderr)
    done.check_returncode()
    written = json.loads((fake / ".claude/settings.json").read_text())
    servers.update(json.loads((fake / ".claude.json").read_text()).get("mcpServers", {}))
    env_settings = written.pop("env", {})
    settings.update(written)
    settings["env"] = env_settings
    for part in ("skills", "agents"):
        if (fake / ".claude" / part).exists():
            shutil.copytree(fake / ".claude" / part, project / ".claude" / part)
    subprocess.run([exe, "open", str(project)], env=env, capture_output=True, check=True)


def ask(prompt, project, env, options, log):
    """One prompt. Returns the result event, the ids of the model calls and the number of compactions."""
    started = time.time()
    command = ["claude", "-p", prompt, *options]
    done = subprocess.run(command, cwd=project, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=SECONDS)
    with log.open("a") as file:
        file.write(done.stdout)
        file.write(json.dumps({"type": "stderr", "text": done.stderr[-2000:]}) + "\n")
    events = [json.loads(row) for row in done.stdout.splitlines() if row.startswith("{")]
    result = next((e for e in reversed(events) if e.get("type") == "result"), {})
    calls = {e["message"]["id"] for e in events if e.get("type") == "assistant"}
    compactions = sum(e.get("subtype") == "compact_boundary" for e in events)
    return result, calls, compactions, time.time() - started


def main(work, task, variant, repetition):
    case = Path(work).resolve() / f"{task}-{variant}-{repetition}"
    project, home = case / "fernway", case / "memorie"
    project.mkdir(parents=True)
    home.mkdir()
    kind, prompts = TASKS[task]
    make_project.main(project, kind == "bug")
    settings = {
        "permissions": {"allow": ["Read", "Edit", "Write", "Bash", "Grep", "Glob", "Skill", "mcp__memorie"]},
        "sandbox": {"enabled": True, "autoAllowBashIfSandboxed": True, "allowUnsandboxedCommands": False,
                    "filesystem": {"allowWrite": [str(home)]}},
    }
    servers = {}
    for command in (["git", "init", "-q"], ["git", "add", "-A"],
                    ["git", "-c", "user.name=Fernway", "-c", "user.email=team@fernway.invalid", "commit", "-qm", "Start"]):
        subprocess.run(command, cwd=project, check=True)
    env = environment(home)
    has_memorie = variant in ("memorie", "memlow")
    if has_memorie:
        set_up_memorie(case, project, home, settings, servers)
        if "hooks" not in settings or not servers:
            sys.exit("Memorie wrote no hooks or no server")
    if variant in ("low", "memlow"):
        env.update(LOW)
        settings.setdefault("env", {}).update(LOW)
    (case / "settings.json").write_text(json.dumps(settings, indent=1))
    (case / "mcp.json").write_text(json.dumps({"mcpServers": servers}))
    options = ["--model", MODEL, "--effort", "medium", "--max-turns", str(MAX_TURNS), "--output-format", "stream-json", "--verbose",
               "--setting-sources", "project", "--settings", str(case / "settings.json"), "--strict-mcp-config",
               "--mcp-config", str(case / "mcp.json"), "--tools", TOOLS + (",Skill" if has_memorie else ""),
               "--permission-mode", "dontAsk"]
    report = {"task": task, "variant": variant, "repetition": repetition, "steps": []}
    answers, session = [], None
    for prompt in prompts:
        try:
            result, calls, compactions, seconds = ask(
                prompt, project, env, options + (["--resume", session] if session else []), case / "log.jsonl")
        except subprocess.TimeoutExpired:
            result, calls, compactions, seconds = {"is_error": True, "result": "timeout"}, set(), 0, SECONDS
        session = result.get("session_id", session)
        answers.append(str(result.get("result", "")))
        report["steps"].append({
            "calls": len(calls), "compactions": compactions, "seconds": round(seconds, 1), "usage": result.get("usage"),
            "models": result.get("modelUsage"), "cost": result.get("total_cost_usd"), "error": bool(result.get("is_error", True)),
            "denials": len(result.get("permission_denials", [])), "ending": result.get("subtype")})
        if report["steps"][-1]["error"]:
            text = answers[-1].lower()
            report["limit"] = "limit" in text and ("usage" in text or "hit your" in text or "reset" in text)
            break
    answers += [""] * (len(prompts) - len(answers))
    report["session"] = session
    report["checks"] = CHECKS[task](project, answers)
    report["passed"] = all(report["checks"].values())
    (case / "report.json").write_text(json.dumps(report, indent=1))
    (case / "answers.json").write_text(json.dumps(answers, indent=1))
    print(task, variant, repetition, "PASS" if report["passed"] else "FAIL", [k for k, v in report["checks"].items() if not v],
          [(s["calls"], s["compactions"], s["seconds"], s["error"]) for s in report["steps"]], flush=True)
    return 3 if report.get("limit") else 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
