# How LLM agents work on this project

Other names for this: agent workflow, software factory, agentic coding, harness
engineering, meta-documentation.

These pages describe how LLM agents do their work here. They also describe which
methods helped and which methods did not help. Copy any part that you like into
your own project.

You can work on Dispatch-R without an LLM and without these pages. Everything
that you need is in [CONTRIBUTING.md](../CONTRIBUTING.md).

## Find a page

| Your question | Page |
|---|---|
| How do we learn from each pull request? | [Retros](retros.md) |
| How does a new session take over work? | [Handoffs](handoffs.md) |
| How do several agents work at once? | [Parallel work](parallel-work.md) |
| How does an agent tell other agents what it learned? | [Notes for other agents](retros.md#leave-a-note-for-other-agents) |
| How can a program show such notes, notice that an agent skipped a step, or make agents wait near a usage limit? | [The plugin for our agents](plugin/README.md) |
| Which experiments helped? | [Trials](trials.md) |
| Which model and which effort level fit a task? | [Choose a model](choose-a-model.md) |
| Which ideas come from other projects? | [Borrowed ideas](borrowed-ideas.md) |
| How much does a task cost? | [Costs](costs.md) |
| Which rules does an agent follow in this repository? | [Rules for LLM coding agents](../docs/process/llm-agents.md) |
| How is the work of an agent reviewed? | [Reviews](../docs/process/review.md) |
| Which programs check the work? | [Checks](../docs/process/checks.md) |

TODO: Add a page on how a task becomes a merged change. Without that page, nobody
can copy the whole process.

## What a page looks like

- Each page covers one topic and starts with the short answer.
- The second line gives other names for the topic. A search for one of those
  names then finds the page.
- The steps on each page work with any LLM tool. If a step works with only one
  tool, the page names the tool.
- Each page gives our results. It also describes what did not work.
- A page may mention plans, handoffs, sessions, and the names of models. This
  folder is the only exception to the rule "No private references" in
  [CONTRIBUTING.md](../CONTRIBUTING.md).
- If a page gives a total from private notes, the page gives the date of the
  total. The page also points out that a reader cannot check the total.

If you change how the agents work, update the page that describes it in the same
pull request.
