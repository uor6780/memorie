# Benchmarks

They run real tasks with Claude Code on a made-up project, with and without Memorie, and check the result.

**They use your own subscription.** Each run is a real `claude -p` session on your account. A round of the long tasks can use a
noticeable part of your limit: one side of L4 took about 0.3 to 0.6 million tokens of new context and up to 13 million of cache reads.
`round` starts everything at once; `compare` and `batch.py` start nothing more after a usage limit.

You need Python 3.9 or later, Git, `claude` signed in, and a built `memorie` (`cargo build --release -p cli`). There is nothing to install.

## Long tasks

```sh
cd bench/long
python3 run.py L3 variants/plain.json 1 --out /tmp/bench      # the smallest one: a few calls
python3 run.py round L4:variants/plain.json:1 L4:/tmp/memorie.json:1 --out /tmp/bench
python3 run.py report --out /tmp/bench                        # the table again, no new run
```

| Task | What it is |
| --- | --- |
| L1 | One session of eleven prompts |
| L2, L2S | Four subagents; L2S leaves out breaking the code by hand |
| L3 | A small job with one skill and one connector |
| L4 | Six subagents, nine tickets each |
| F1 | Functions, not cost: a hand-off and a compaction |

A variant is a JSON file. For Memorie, with the full path of your build:

```json
{"name": "default", "memorie_bin": "/path/to/target/release/memorie"}
```

- `variants/plain.json` is the side without Memorie. If your own setup has Memorie, it hides its agents, server and skills there and
  gives `general-purpose` a text like Claude Code's own.
- `"load": "desktop"` adds nine made-up connectors. Use it on both sides.
- `"install"` is a list of extra words for `memorie install claude`.

The long tasks load your real user settings, skills and connectors, but do not change them. Memorie is installed only in the temporary copy.
Claude Code keeps the transcripts of the runs in its usual folder.

## Three real jobs, several builds

`bench/save/` compares no Memorie with one or more builds on a long chat, a job for four subagents and a repair in unknown code. It loads
none of your settings. Each build installs itself in a throwaway home.

```sh
python3 bench/save/test_jobs.py
python3 bench/save/save.py run --out /tmp/save --side plain --side old=/path/to/memorie --side new=/path/to/memorie --reps 3
python3 bench/save/save.py report --out /tmp/save
```

It calls a difference real only when it is larger than the spread of the runs. A run that fails stays in the tables.

## Short tasks

These load no user settings:

```sh
MEMORIE_BIN=/path/to/memorie python3 bench/batch.py /tmp/short A-plain-1 A-memorie-1
python3 bench/report.py /tmp/short
```

Results: [docs/evaluation.md](../docs/evaluation.md). The figures of the site and the README come from the newest file in `results/`,
which has every run.
