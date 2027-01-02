# Borrowed ideas

Other names for this: prior art, sources, inspiration, related work, further
reading.

Many of our methods come from other people. This page lists the ideas that we
use and the ideas that we want to try. We copied no code from the projects on
this page.

## Ideas that we use

| Idea | Source | Our page |
|---|---|---|
| Treat each change to the way agents work as a trial. Many changes show no clear effect. | [How Do Coding-Agent Harnesses Self-Evolve?](https://arxiv.org/abs/2610.34938) | [Trials](trials.md) |
| Start with low effort. If a check fails, use more. | [What Effort Level Should I Choose?](https://arxiv.org/abs/2610.34491) | [Choose a model](choose-a-model.md) |
| Estimate the cost of a task from the cost of past tasks. In the study, agents predicted far too few input tokens for their own work. After the authors corrected for that, the predictions were more accurate than estimates from past tasks. One prediction used 13% of the tokens of a task. | [How Do AI Agents Spend Your Money?](https://arxiv.org/abs/2604.22750) | Our page gives [how often our estimates were right](costs.md#how-often-our-estimates-were-right). |

## Ideas that we want to try

TODO: Try each of these ideas. If an idea helps, move it to "Ideas that we use".
If it does not help, describe it on the page about [trials](trials.md). The
ideas could catch mistakes that our reviews miss.

- **Test the reviewers on known bugs.** Pick several old changes in which
  somebody later found a bug. Give the changes to a reviewer, and count the bugs
  that the reviewer finds. The idea comes from [a test of code review
  agents](https://arxiv.org/abs/2610.13668). The leading agent in that test
  found 72% of the bugs with its first five comments.
- **Report only a change that makes a check weaker.** A program compares the
  settings of the checks before and after a change. If a check became stricter,
  the program reports nothing. The idea comes from
  [software-factory](https://github.com/nicolasmelo1/software-factory/blob/main/docs/concepts/locking-the-guardrail.md).
- **Check that the quotes of a reviewer are real.** If a reviewer quotes a line,
  a program looks for the line in the file that the reviewer names. The idea
  comes from
  [toppingout](https://github.com/kaithoughtarchitect/toppingout/blob/main/skills/f-audit/audit-gate.mjs).
  We added `scripts/check-review-quotes.py` on December 28, 2026, to check the
  quotes in our own reviews. The page about [trials](trials.md) will have the
  result.
- **Watch the quality of the code over time.** In
  [SlopCodeBench](https://arxiv.org/abs/2603.24755), the code usually got worse
  while an agent kept adding to it. With better instructions, the code started
  out better. It still got worse just as fast.
- **Remove one part of the process at a time.** The result shows whether the
  part still helps. The idea comes from [Harness design for long-running
  application
  development](https://www.anthropic.com/engineering/harness-design-long-running-apps).

## Why we use no ready-made program

Other people have published programs that do every step from a task to a merged
change. In December 2026, we looked for one that fits this project, and found
none. One reason is that some of them merge a change without a person. In this
project, a person reads and merges the work of an agent.

## Add an idea

Link to the source. Describe the idea in your own words. Never copy code from a
project whose license does not let you use it, or from a project with no license.
Before you quote a number from a source, read the source yourself.
