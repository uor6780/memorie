"""Adds up the runs of a work dir: python3 report.py <work dir>"""
import json
import sys
from pathlib import Path

HEAD = "| Run | Passed | Calls | Cache read | Cache write | Output | Weighted cost | Seconds | Compactions |"


def tokens(log):
    """All tokens of a run. `usage` leaves out the calls that write a compaction's summary; this field has them."""
    total = [0, 0, 0, 0]
    names = ("cacheReadInputTokens", "cacheCreationInputTokens", "outputTokens", "inputTokens")
    for row in log.read_text().splitlines():
        event = json.loads(row)
        if event.get("type") == "result":
            for use in event["model_usage_since_last_result"].values():
                total = [sum_ + use[name] for sum_, name in zip(total, names)]
    return total


def main(work):
    print(HEAD + "\n|" + " --- |" * 9)
    for file in sorted(Path(work).glob("*/report.json")):
        run = json.loads(file.read_text())
        read, write, output, fresh = tokens(file.with_name("log.jsonl"))
        # Fresh input is billed at 1. It is a few tokens per call here.
        weighted = read * 0.1 + write * 1.25 + output * 5 + fresh
        failed = [name for name, good in run["checks"].items() if not good]
        print(f"| {file.parent.name} | {'yes' if not failed else 'no: ' + ', '.join(failed)} | {sum(s['calls'] for s in run['steps'])}"
              f" | {read:,} | {write:,} | {output:,} | {weighted:,.0f} | {sum(s['seconds'] for s in run['steps']):.0f}"
              f" | {sum(s['compactions'] for s in run['steps'])} |")


if __name__ == "__main__":
    main(sys.argv[1])
