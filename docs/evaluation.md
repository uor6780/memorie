# Does Memorie save tokens, with work as good?

**On a task done by six subagents, yes: 47% fewer tokens.** 4 runs with Memorie 0.1.4 processed 17.7M tokens, 4 without it 33.5M.
Weighted by price, where a token read from the cache counts a twentieth, that was 21% less. The hidden checks passed 284 of 284 with Memorie and 284 of 284 without.

It is this one task, with one model. **What you save each day depends on your use:** most of the saving comes from subagents that start small. `memorie usage --savings` and the app count your own.

**A new chat on a project in progress** was measured apart, for 0.1.5: right in 12 of 12 runs, with fewer tokens in 7 of 12. See
[below](#a-new-chat-on-a-project-in-progress).

**0.1.7 saves nothing measurable over 0.1.6** on three other jobs, and does them as well. See [below](#three-real-jobs-with-017).

## The current result for subagents

Claude Code 2.1.353, `claude-sonnet-5-5` at medium effort, default install of Memorie, the same prompt, project, skills and connectors on both sides. All 8 runs that were started are here.

| Pair | Tokens without | Tokens with | Price without / with | Checks passed | Time | Subagents Claude chose, with Memorie |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 8,604,034 | 4,579,984 | 1,603,723 / 1,279,857 | 71 / 71 of 71 | 172 s / 154 s | 6 memorie-light |
| 2 | 7,888,761 | 4,514,340 | 1,525,272 / 1,275,250 | 71 / 71 of 71 | 154 s / 156 s | 6 memorie-light |
| 3 | 8,896,774 | 4,115,384 | 1,584,442 / 1,185,029 | 71 / 71 of 71 | 151 s / 144 s | 6 memorie-light |
| 4 | 8,118,438 | 4,494,095 | 1,599,822 / 1,221,672 | 71 / 71 of 71 | 169 s / 150 s | 6 memorie-light |
| **All** | **33,508,007** | **17,703,803** | **-21%** | 284 / 284 of 284 | 151 s a run against 162 s | |

- **Tokens** are everything the model processed, once per call, subagents included: new input, cache writes, cache reads and output. Cached tokens
  count whole, and they were 93% of the total without Memorie and 90% with it. So the percentage of tokens is not a percentage of a bill.
- **Price** is in tokens of new input: cache reads count a twentieth, writes that last 5 minutes x1.25 (subagents), writes that last an hour x2 (the main
  chat) and output x5, as Claude Sonnet 5.5 is priced. How a subscription counts cached tokens is not published.
- **Corrected on 26 December 2026.** Until then this page said 28% less by price, because it counted cache reads at a tenth, the price of other models, and
  every write at x1.25. The tokens, the runs and the checks are the same. The kind of write was not saved with these runs, so it is the one that Claude Code
  reports today for the main chat and for subagents.
- **Spread:** one run took 7.9M to 8.9M without Memorie and 4.1M to 4.6M with it.
- **The task:** six packages of a made-up Python project, each with nine tickets, one subagent per package. The prompt names no kind of subagent.
  This favours Memorie: the subagents need only files and the shell, so `memorie-light` can do all of it.
- **Where the saving comes from:** each subagent started at about 15,800 tokens instead of 45,100, and every later call pays that start again.
- **The number of runs was fixed before the first one.** Two pairs ran at the same time, plain first in each, in two rounds.
- **The plain side** ran on a computer that has Memorie. There its agents, server and skills were hidden, its hooks had no memory to
  read, and `general-purpose` got a text written like Claude Code's own.

Every run, with each kind of token: [bench/results/0.1.4.json](../bench/results/0.1.4.json).

### The version before, 0.1.3: 9%

The same task was run first with 0.1.3, two pairs: 14,876,246 tokens without and 13,527,814 with, **9% less** (4% in price). All 142 checks passed on each side.

| Pair | Tokens without | Tokens with | Price without / with | Checks passed | Time | Subagents Claude chose, with Memorie |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 6,826,792 | 4,356,911 | 1,475,588 / 1,254,105 | 71 / 71 of 71 | 179 s / 188 s | 6 memorie-light |
| 2 | 8,049,454 | 9,170,903 | 1,602,995 / 1,705,077 | 71 / 71 of 71 | 206 s / 217 s | 6 general-purpose |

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

## Three real jobs with 0.1.7

**0.1.7 lost no check, and saved nothing measurable over 0.1.6.** Both passed every check in 18 of 18 runs. Every difference between them is smaller than the
spread of the runs. In the long chat 0.1.7 used 9% more tokens on average, also within the spread.

**Against no Memorie, only the job with subagents used clearly fewer tokens: 37% fewer, 18% less by price.** 0.1.6 already saved that. The long chat and the
repair showed no clear saving.

| Job | Side | Runs with every check right | Tokens: average (lowest to highest) | Price: average (lowest to highest) | Time |
| --- | --- | --- | --- | --- | --- |
| Long chat | No Memorie | 3 of 3 | 2,183k (2,083k to 2,335k) | 661k (620k to 736k) | 343 s |
| Long chat | 0.1.6 | 6 of 6 | 2,126k (1,881k to 2,280k) | 628k (528k to 681k) | 293 s |
| Long chat | 0.1.7 | 6 of 6 | 2,313k (2,130k to 2,602k) | 672k (578k to 728k) | 313 s |
| Four subagents | No Memorie | 3 of 3 | 1,212k (1,147k to 1,316k) | 375k (367k to 382k) | 72 s |
| Four subagents | 0.1.6 | 6 of 6 | 764k (691k to 816k) | 313k (298k to 321k) | 62 s |
| Four subagents | 0.1.7 | 6 of 6 | 767k (638k to 938k) | 307k (292k to 332k) | 59 s |
| Repair | No Memorie | 1 of 3 | 617k (537k to 715k) | 170k (164k to 179k) | 65 s |
| Repair | 0.1.6 | 6 of 6 | 550k (468k to 630k) | 184k (175k to 189k) | 60 s |
| Repair | 0.1.7 | 6 of 6 | 507k (384k to 578k) | 172k (162k to 177k) | 48 s |

- **Long chat:** several prompts in one chat that compacts two or three times. **Four subagents:** one job in four alike pieces. **Repair:** faults in code that
  no document describes, one of them present in two places.
- **The repair** was right in 1 of 3 runs without Memorie. One run missed the second copy of a fault, another a case with zero weights. An earlier round gave
  1 of 3 without Memorie and 3 of 3 with 0.1.6. That points to better work, but six runs without Memorie are few.
- **A difference counts as real** only when it is larger than the gap between the lowest and the highest run of either side.
- **Price** is counted as in the section above, with the kind of each write taken from the runs.

Every run that was started in this round, in order:

| Job | Side | Tokens | Checks passed | Compactions |
| --- | --- | --- | --- | --- |
| Long chat | No Memorie | 2,083,242; 2,335,177; 2,131,579 | 24/24; 24/24; 24/24 | 2; 3; 2 |
| Long chat | 0.1.6 | 2,279,846; 2,268,161; 1,880,668; 2,149,925; 2,052,828; 2,127,207 | 24/24; 24/24; 24/24; 24/24; 24/24; 24/24 | 3; 3; 2; 3; 3; 2 |
| Long chat | 0.1.7 | 2,130,394; 2,356,044; 2,338,461; 2,246,385; 2,601,691; 2,207,237 | 24/24; 24/24; 24/24; 24/24; 24/24; 24/24 | 2; 3; 3; 3; 3; 3 |
| Four subagents | No Memorie | 1,173,207; 1,147,175; 1,316,174 | 12/12; 12/12; 12/12 | 0; 0; 0 |
| Four subagents | 0.1.6 | 788,424; 796,827; 815,904; 781,010; 691,238; 707,611 | 12/12; 12/12; 12/12; 12/12; 12/12; 12/12 | 0; 0; 0; 0; 0; 0 |
| Four subagents | 0.1.7 | 637,600; 938,249; 686,221; 933,856; 692,505; 712,540 | 12/12; 12/12; 12/12; 12/12; 12/12; 12/12 | 0; 0; 0; 0; 0; 0 |
| Repair | No Memorie | 715,379; 536,701; 598,425 | 11/14; 13/14; 14/14 | 0; 0; 0 |
| Repair | 0.1.6 | 539,119; 505,491; 468,302; 629,952; 574,842; 582,267 | 14/14; 14/14; 14/14; 14/14; 14/14; 14/14 | 0; 0; 0; 0; 0; 0 |
| Repair | 0.1.7 | 577,778; 569,351; 540,269; 404,404; 383,673; 564,692 | 14/14; 14/14; 14/14; 14/14; 14/14; 14/14 | 0; 0; 0; 0; 0; 0 |

How it was done, and what it does not show:

- `claude-sonnet-5-5`, one made-up project, hidden checks written by us, four made-up connectors on every side, none of the person's settings or skills.
  A build made shortly before the release was tested. [bench/save](../bench/README.md#three-real-jobs-several-builds) runs it again, and
  [the results](../bench/results/0.1.7-jobs.json) are saved.
- The first three runs of each side were interleaved. Runs 4 to 6 of 0.1.6 and 0.1.7 came afterwards, with no runs without Memorie beside them.
- The long chat had a window of 100,000 tokens on all sides, so that it compacts. It tests what is kept after a compaction. **Compacting earlier, where 0.1.7
  should save most, was not tested:** no job was long enough, and no subagent came near its limit.
- One check was removed on all sides before this round, because it asked for something that no document of the project says. It had failed one run of 0.1.6 in the
  earlier round.

## A new chat on a project in progress

From 0.1.5, a new chat starts with what the person said in earlier chats, where the work stands and the files the request needs. We compared it with a
new Claude Code chat without Memorie, on the same files and with the same prompt.

**It continues correctly: 12 of 12 runs right, with 75 of 75 decisions kept.** Without Memorie it was 71 of 75, after a second prompt in three chats: those were only told
"carry on" and did none of the work until the person explained it again.

**It is not always fewer tokens.** It took fewer in 7 of the 12 pairs. In the second count that was 15% fewer on average, but single runs took up to 24% more,
and up to 45% more in the first count. Weighted by price, the second count was 3% dearer with Memorie and the first 12%.

There were two counts, because the first one led to changes. Each used projects that only the tester had seen, and the first count's were not used again.
"Checks" are hidden tests of the work, "decisions" are hidden tests of what the person had said or settled in earlier chats.

### Second count: the build 0.1.5 comes from

Later changes only touch how names and saved texts are printed.

- **Large:** 260 files of SQL reports for a theatre. Two finished chats, then the next report, described in words.
- **Carry on:** a small C program for a pottery kiln. One chat, cut off seconds after its last request; the new chat is only told "carry on".

| Run | Without: tokens | Calls | Checks | Decisions | With: tokens | Calls | Checks | Decisions | Tokens with Memorie |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Large 1 | 274,722 | 8 | 9/9 | 7/7 | 133,274 | 4 | 9/9 | 7/7 | -51% |
| Large 2 | 169,298 | 6 | 9/9 | **6/7** | 196,089 | 6 | 9/9 | 7/7 | **+16%** |
| Large 3 | 234,447 | 7 | 9/9 | 7/7 | 163,925 | 5 | 9/9 | 7/7 | -30% |
| Carry on 1 | 235,553 | 8 | 7/7 | 5/5 | 292,784 | 8 | 7/7 | 5/5 | **+24%** |
| Carry on 2 | 259,376 | 8 | 7/7 | 5/5 | 286,009 | 7 | 7/7 | 5/5 | **+10%** |
| Carry on 3 | 389,442 | 12 | 7/7 | 5/5 | 252,234 | 7 | 7/7 | 5/5 | -35% |

On average: large 27% fewer, "carry on" 6% fewer, all six 15% fewer.

**In "carry on", the figures without Memorie are for two prompts.** At its first answer that side had done none of the remaining work in 3 of 3, for 99,734, 79,538 and
99,738 tokens, with 3 of 7 checks and 1 of 5 decisions. The person then explained what was left. That second prompt was fixed before the runs, for either
side. Memorie never needed it.

### First count: a build before 0.1.5

- **Small:** four plain web pages with the menu of a café. One finished chat, then one more page.
- **Large:** 224 files of a TypeScript server for a boatyard. Two finished chats, then the next function, described in words.

| Run | Without: tokens | Calls | Checks | Decisions | With: tokens | Calls | Checks | Decisions | Tokens with Memorie |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Small 1 | 96,755 | 4 | 5/5 | 6/6 | 53,449 | 2 | 5/5 | 6/6 | -45% |
| Small 2 | 96,297 | 4 | 5/5 | 6/6 | 53,884 | 2 | 5/5 | 6/6 | -44% |
| Small 3 | 97,480 | 4 | 5/5 | 6/6 | 54,298 | 2 | 5/5 | 6/6 | -44% |
| Large 1 | 219,593 | 7 | **8/9** | **6/7** | 317,589 | 7 | 9/9 | 7/7 | **+45%** |
| Large 2 | 220,733 | 7 | **8/9** | **6/7** | 265,825 | 6 | 9/9 | 7/7 | **+20%** |
| Large 3 | 283,319 | 8 | **8/9** | **6/7** | 172,788 | 4 | 9/9 | 7/7 | -39% |

On average: small 44% fewer, large 4% more, all six 9.5% fewer. In every large run without Memorie, the chat broke a rule that the person had only said in an earlier chat.

**Why some runs cost more:** what Memorie hands over is part of every call. It pays off when it saves calls, and costs when it does not.

**How it was done:** Claude Code with `claude-sonnet-5-5` at medium effort. The number of runs was fixed before the first and every counted run is here. The earlier chats
were recorded with Memorie, and both sides started from the files they left. Tokens are counted as above: every kind, cached ones whole. Without a model, each
untouched project fails the checks and a reference solution passes them all.

**Limits**

- One model, four made-up projects, three runs of each. Earlier chats were short: one or two, with three to five requests in all.
- The checks were written by the project itself, not by an outside party.
- One check of the first count, for the line in the change log, missed correct lines on both sides. It was corrected after the runs, for both, and the results were checked again.
- In the second count, the memory came from the build of the first count, as after an update.
- One run with Memorie, "carry on" 2, lost a call to a leftover file of another run. It counts as it is.

While 0.1.5 was being made, its last two builds each broke one decision in one of three runs of a project used for tuning, so 75 of 75 is not a promise.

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

**It saved when subagents did most of the work, with one mistake in the largest test.** That task cost 41% less with Memorie, but
a subagent also wrote in a file it had been told not to touch. Everyday savings were smaller: replaying a real 30-day history
gave an **estimated 21% to 25% off all use** (26% to 32% if cached tokens count in full). Its last seven days alone gave 6% to 10%
(10% to 15% in full). Part of that came from a setting that no live run has tested yet.

Two costs are shown because how a subscription counts cached tokens is not published. **Full** counts cache reads
whole, cache writes x1.25, output x5 and other input x1. **Price** was corrected for round four as above. The prices of rounds two and three and of the
30-day replay could not be: they count cache reads at a tenth, twice their real price, and so show too large a saving.

### Every round

Default install of that time against the same Claude Code setup without Memorie.

| Round | Task | Runs, without / with | Passed, without / with | Price | Full | Time |
| --- | --- | --- | --- | --- | --- | --- |
| Four | Six subagents, nine tickets each | 1 / 1 | 1/1, **0/1** | **-41%** | **-63%** | -14% |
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
| Price | 322,034 | 173,296 | -46% |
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
replay 26 of 1,487 subagents cost over 2% more, the worst 19%. In that version main sessions
that start above 85,000 tokens were not changed; 0.1.7 covers starts up to 140,000.
Subagents of other types keep their own start. The replay assumes the agent works the same way, and it leaves out:

- fewer calls, shorter output, the smaller start of main sessions and any task done again;
- what the round-four mistake would cost a person to find and fix.

**It depends on the setup.** In that history subagents were about 80% of the cost and started at 90,000 tokens (median), because
many connectors were installed. The last week saves less because two very long conversations weigh heavily in it, and its
subagents started at only 43,000 tokens but carried 149,000 per call, so a smaller start changes less of each call.

Projecting round four gives a larger saving from the light start alone, but it treats every subagent as a run of 26 calls. The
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

- The task with six subagents was measured with 0.1.4, 4 runs a side, and not again. 0.1.7 was measured on three other jobs, 3 to 6 runs a side.
- Up to 0.1.2 there are one or two runs per case. Everything is one model and one project. Differences under about 20% can be chance.
- Round four and the current result favour Memorie: no step needs a missing tool, and its six pieces are alike.
- Tasks changed between rounds. The step that breaks functions by hand was removed after round two, on both sides.
- The replay counts tokens only. It says nothing about quality.
- Not tested: agents other than Claude Code, repositories of more than a few hundred files, and new chats on projects with months of history.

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
