# Does Memorie save tokens, with work as good?

**On a task done by six subagents, yes: 47% fewer tokens.** 4 runs with Memorie 0.1.4 processed 17.7M tokens, 4 without it 33.5M.
Weighted by price, where cached tokens count a tenth, that was 28% less. The hidden checks passed 284 of 284 with Memorie and 284 of 284 without.

It is this one task, with one model. **What you save each day depends on your use:** the saving comes from subagents that start small. A session without
subagents was not measured with this version, so expect little there. `memorie usage --savings` and the app count your own.

## The current result

Claude Code 2.1.353, `claude-sonnet-5-5` at medium effort, default install of Memorie, the same prompt, project, skills and connectors on both sides. All 8 runs that were started are here.

| Pair | Tokens without | Tokens with | Price without / with | Checks passed | Time | Subagents Claude chose, with Memorie |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 8,604,034 | 4,579,984 | 1,948,897 / 1,429,040 | 71 / 71 of 71 | 172 s / 154 s | 6 memorie-light |
| 2 | 7,888,761 | 4,514,340 | 1,836,017 / 1,421,273 | 71 / 71 of 71 | 154 s / 156 s | 6 memorie-light |
| 3 | 8,896,774 | 4,115,384 | 1,945,295 / 1,313,282 | 71 / 71 of 71 | 151 s / 144 s | 6 memorie-light |
| 4 | 8,118,438 | 4,494,095 | 1,920,938 / 1,368,447 | 71 / 71 of 71 | 169 s / 150 s | 6 memorie-light |
| **All** | **33,508,007** | **17,703,803** | **-28%** | 284 / 284 of 284 | 151 s a run against 162 s | |

- **Tokens** are everything the model processed, once per call, subagents included: new input, cache writes, cache reads and output. Cached tokens
  count whole, and they were 93% of the total without Memorie and 90% with it. So the percentage of tokens is not a percentage of a bill.
- **Price** counts cache reads at a tenth, cache writes x1.25 and output x5. How a subscription counts cached tokens is not published.
- **Spread:** one run took 7.9M to 8.9M without Memorie and 4.1M to 4.6M with it.
- **The task:** six packages of a made-up Python project, each with nine tickets, one subagent per package. The prompt names no kind of subagent.
  This favours Memorie: the subagents need only files and the shell, so `memorie-light` can do all of it.
- **Where the saving comes from:** each subagent started at about 15,800 tokens instead of 45,100, and every later call pays that start again.
- **The number of runs was fixed before the first one.** Two pairs ran at the same time, plain first in each, in two rounds.
- **The plain side** ran on a computer that has Memorie. There its agents, server and skills were hidden, its hooks had no memory to
  read, and `general-purpose` got a text written like Claude Code's own.

Every run, with each kind of token: [bench/results/0.1.4.json](../bench/results/0.1.4.json).

### The version before, 0.1.3: 9%

The same task was run first with 0.1.3, two pairs: 14,876,246 tokens without and 13,527,814 with, **9% less** (5% in price). All 142 checks passed on each side.

| Pair | Tokens without | Tokens with | Price without / with | Checks passed | Time | Subagents Claude chose, with Memorie |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 6,826,792 | 4,356,911 | 1,734,423 / 1,393,781 | 71 / 71 of 71 | 179 s / 188 s | 6 memorie-light |
| 2 | 8,049,454 | 9,170,903 | 1,919,848 / 2,076,002 | 71 / 71 of 71 | 206 s / 217 s | 6 general-purpose |

In one run Claude gave all the work to `memorie-light`, in the other to `general-purpose`, which starts as large as the built-in one and saves nothing.
So 0.1.4 describes the two better: which one has every tool, and which one does work with files and the shell for less. Nothing else was changed in them.
**The new text was written after seeing that result and tried on this same prompt,** six starts with each text, then measured again from zero.

| Which one Claude picks, Sonnet | Before | 0.1.4 |
| --- | --- | --- |
| The prompt of this task: `memorie-light` | 2 of 6 | 6 of 6 |
| Three small file tasks: `memorie-light` | not run | 9 of 9 |
| A task that needs a skill: `general-purpose` | not run | 3 of 3 |
| A task that needs a connector: `general-purpose` | not run | 3 of 3 |

The six skill and connector tasks were answered right, and the three bug fixes passed.

## What subagents start with

`general-purpose` now has every tool, skill, connector and MCP server that Claude Code gives to subagents, and can start others.
That makes it start as large as the built-in one. Tokens of the first call, one session per column with one subagent of each type:

| Subagent | Small setup (Haiku) | Large real setup (Haiku) | Large real setup (Sonnet) |
| --- | --- | --- | --- |
| Built-in, with every tool | 11,558 | 27,002 | 27,004 |
| Memorie's up to 0.1.2 | 5,778 | 9,660 | 9,640 |
| Memorie's `general-purpose` now | 11,466 | 26,781 | 26,783 |

**`memorie-light`, measured later,** starts at about 6,000 tokens against 11,800 in the small setup, and 9,650 against 26,800 in the large one.

- **Small setup:** 22 skills and one made-up MCP server with 41 tools. The built-in one is `general-purpose`.
- **Large setup:** one person's own settings, about 180 skills and seven connected servers, with hooks off and skills listed
  with descriptions. The built-in one is `claude`, which also has every tool; in the small setup it started at 11,687.
- **What the abilities weigh,** in the small setup, added to the short one: the skill list 3,531 tokens, starting agents 1,774,
  and about 600 for the names of the server's 41 tools and its place in the list. Those tools load on demand.

| Check, with the new subagent | Result |
| --- | --- |
| Opens a skill with the Skill tool, when the task does not name it | 3 of 3 |
| Finds and calls a tool of a made-up MCP server, when the task does not name it | 3 of 3 |
| Starts another agent and uses its answer | 1 of 1 |

**Which one Claude picks,** with the descriptions of 0.1.3. The prompt asked to delegate a task and named no subagent, skill or server. Same Claude Code version, small tasks, and Haiku,
Sonnet and Opus together, most runs with Haiku:

| Task | `memorie-light` | `general-purpose` | Built-in `Explore` |
| --- | --- | --- | --- |
| Only files: fix a bug, add type hints, list functions | 27 of 36 | 2 of 36 | 7 of 36 |
| Needs a skill | 1 of 12 | 11 of 12 | 0 |
| Needs a connector | 0 | 12 of 12 | 0 |

All 24 skill and connector tasks were answered correctly, and all 12 bug fixes passed their test. This shows the choice, not a saving on whole tasks.

**The skill list.** In the large setup, with only the made-up server connected, the main session was asked something that one skill answers, without naming it. With names alone, Haiku
used the Skill tool in 0 of 4 runs and searched the disk instead; with descriptions, in 4 of 4. Sonnet used it in its one run
of each. Descriptions made its start larger: 34,460 tokens against 26,640 with Haiku, 33,837 against 26,017 with Sonnet.

Run with Claude Code 2.1.353, `claude -p`, `claude-haiku-5-5` and `claude-sonnet-5-5`. The sizes are the usage that Claude Code reports.

**Older versions from here on.** They gave every subagent fewer tools and listed skills by name alone. Both limited Claude, so both are gone,
and none of these figures is of the current version.

## Results up to 0.1.2

**It saved when subagents did most of the work, with one mistake in the largest test.** That task cost 48% less with Memorie, but
a subagent also wrote in a file it had been told not to touch. Everyday savings were smaller: replaying a real 30-day history
gave an **estimated 21% to 25% off all use** (26% to 32% if cached tokens count in full). Its last seven days alone gave 6% to 10%
(10% to 15% in full). Part of that came from a setting that no live run has tested yet.

Two costs are shown because how a subscription counts cached tokens is not published. **Price** counts cache reads at a
tenth; **full** counts them whole. In both, cache writes count x1.25, output x5 and other input x1.

### Every round

Default install of that time against the same Claude Code setup without Memorie.

| Round | Task | Runs, without / with | Passed, without / with | Price | Full | Time |
| --- | --- | --- | --- | --- | --- | --- |
| Four | Six subagents, nine tickets each | 1 / 1 | 1/1, **0/1** | **-48%** | **-63%** | -14% |
| Three | Four short subagents, large setup | 1 / 1 | 1/1, 1/1 | -14% | -17% | -34% |
| Two | Four subagents | 1 / 2 | 1/1, 2/2 | -9% | -10% | -10% |
| Two | One long session, no subagents | 1 / 2 | 1/1, 2/2 | -19% | -26% | -4% |
| Two | A small job, one skill and one connector | 2 / 1 | 2/2, 1/1 | -7% | +7% | same |

In the long session, plain runs of nearly the same task differed by 21%. Against the mean of all three, the saving is 11%.

### Round four, the long subagents

| Per subagent, mean of six | Without | With Memorie | Change |
| --- | --- | --- | --- |
| First call, tokens | 94,635 | 15,616 | -83% |
| Calls | 18.3 | 18.3 | 0% |
| Tokens added per call | 2,372 | 2,029 | -14% |
| Price | 426,132 | 202,843 | -52% |
| Full | 2,299,903 | 734,674 | -68% |
| Whole task passed | 70 of 70 checks | **69 of 70** | |

- **The failed check:** "nothing else touched". One subagent added 14 lines meant for its package to the project's main README,
  because it thought an earlier `cd` still held. It put them in the right place too, but left the stray ones. The same
  subagent ran a Git command although Git was forbidden.
- **Changed since, not checked:** two sentences of the text subagents receive were rewritten to avoid this mistake. No run has tested them.
- **What was as good:** all 54 tickets passed their hidden checks on both sides. Subagents with Memorie wrote fewer new tests
  (204 against 229), but on both sides they caught every defect that could be put back on purpose (29 each).
- **Where the saving comes from:** the smaller start, not fewer calls.

### Rounds two and three

- **Subagents that need more:** one in four needed a connector that light subagents lack. It got one with every tool, which cost
  53% more than the plain one with the same job; the three light ones cost 56% less. In the real history 1.3% of launches used a tool that light ones lack.
- **Instructions kept (round two):** the prompt asked to break each function five ways by hand. With Memorie 8 of 8 modules got it,
  without it 2 of 4.
- **Functions (round three):** a hand-off to the full subagent and two compactions with a saved note worked. One of 17 checks failed: it
  looked for something Claude Code does not write in its records, so it could not have passed.

## What to expect in daily use

**Estimate for the subagents of 0.1.2, not a measurement.** The first two parts no longer apply. It replays 1,644 real sessions with 48,000 calls, at their real lengths, pauses and sizes, and changes
only this. Savings are parts of all use; where two replays differed, the smaller one is used:

| Part | Price | Full |
| --- | --- | --- |
| Light subagents, starting at 15,000 to 30,000 tokens | -17% to -22% | -20% to -25% |
| Hand-offs: 1.3% of launches, each paying a full subagent as well | +1.5% | +1.5% |
| Light subagents compacted near 200,000 tokens (`autoCompactWindow: 233000`) | -5% | -8% |
| **Last 30 days, together** | **-21% to -25%** | **-26% to -32%** |
| **Last 7 days, together** | **-6% to -10%** | **-10% to -15%** |

**No live run has tested the compaction of subagents.** Its saving was replayed on top of the light start, so the two can be added. In that
replay 26 of 1,487 subagents cost over 2% more, the worst 19%. Main sessions that start above 85,000 tokens are not changed.
Subagents of other types keep their own start. The replay assumes the agent works the same way, and it leaves out:

- fewer calls, shorter output, the smaller start of main sessions and any task done again;
- what the round-four mistake would cost a person to find and fix.

**It depends on the setup.** In that history subagents were about 80% of the cost and started at 90,000 tokens (median), because
many connectors were installed. The last week saves less because two very long conversations weigh heavily in it, and its
subagents started at only 43,000 tokens but carried 149,000 per call, so a smaller start changes less of each call.

Projecting round four gives 32% to 38% of the price from the light start alone, but it treats every subagent as a run of 26 calls. The
replay uses the real mix, where half make 13 or fewer, so it is the figure to trust. `memorie usage --simulate` replays your own chats.

## Tried and dropped

| Idea | Why |
| --- | --- |
| Subagents with fewer tools, for every task, and workflow agents changed to that type | The largest saving, but they lacked skills, connectors and other agents. A task that needed one had to be started again |
| Skills listed by name alone | Claude chooses a skill by its description. About 7,800 tokens per call with 180 skills, but skills went unused |
| Hiding unused connectors from the main session (`--lean-main`) | 12% cheaper in the long session but its run failed; 57% dearer in the small job. An option, not the default |
| Asking the agent to save a note before compaction | No cheaper in trials, and the agent rewrote it needlessly; the note is now optional |
| A window of 500,000 tokens for large main sessions | Claude Code already compacts near 367,000 by itself, so it would cost 2% more (4% in full) |
| Compacting at 40,000 tokens | Summaries and rewritten cache took back what it saved |
| Shortening long output as a main saving | Under 1% in the real history |
| Keeping the cache of subagents for an hour | About 4% dearer in the replay |
| Reading the project map before short tasks | A larger context, no fewer tokens |

## Method

- **Runs:** `claude -p` with `claude-sonnet-5-5` at medium effort on a made-up depot service in Python. Both sides started together, except
  the small job, whose plain runs came earlier. Real user settings and skills were loaded, plus made-up connectors.
- **Checks:** hidden from the agent and tested without a model before round four: an untouched project fails, a reference solution
  passes all 70. The current runs have 71, with "finished". A task was fixed before its round and not changed after it; a run that fails stays in the tables.
  In round one, three checks turned out to be wrong or unclear. Two were corrected and finished runs checked again; one was removed.
- **Large setup:** the subagent tasks of rounds three and four add nine made-up connectors to both sides, an imitation of a desktop start.
- **Cost:** from Claude Code's own records, subagents and compactions included. The first call is priced as if nothing was cached.

## Limits

- The current version was compared on one task only, 4 runs a side. The long session without subagents was not run again.
- Up to 0.1.2 there are one or two runs per case. Everything is one model and one project. Differences under about 20% can be chance.
- Round four and the current result favour Memorie: no step needs a missing tool, and its six pieces are alike.
- Tasks changed between rounds. The step that breaks functions by hand was removed after round two, on both sides.
- The replay counts tokens only. It says nothing about quality.
- Not tested: agents other than Claude Code, large repositories, and whether memory from earlier sessions saves work.

## History

**Round one** (default install, before the last changes): four subagents -39%, small job -6%, long session +6% with one
of two runs failed. Tasks were made harder or clearer after it, so it is not comparable with round two.

**Before light subagents**, Memorie saved nothing. Subagents were off, and sessions started with an empty memory.

| Test | Passed, without / with | Cost with Memorie |
| --- | --- | --- |
| Trace an event through 14 handlers | 2/3, 3/3 | +6% |
| Fix a rounding fault in two places | 2/2, 2/2 | +13% |
| Add a feature across packages | 2/2, 2/2 | 0% |
| One session of five prompts | 2/2, 1/1 | -3% |
| The same, compacted at 40,000 tokens | 2/2, 2/2 | +19% |
| Six questions on a small project (Haiku) | 6/6, 6/6 | +11%, and 18% slower |

A second round with a shorter text after compaction still cost 2% to 9% more. The causes were a larger first call and the
map being read before every short task. Those findings led to the present design.

To repeat any of it, see [bench/README.md](../bench/README.md).
