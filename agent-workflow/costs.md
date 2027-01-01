# The cost of a task and ways to lower it

Other names for this: token usage, context size, prompt caching, cost estimates.

Most of the cost of our agents' work comes from the length of the conversation.
Each request to the model sends the conversation so far again, so a long session
pays for the same text many times. To lower the cost, start each task in a new
session, load less at the start, keep the output of commands short, and do not
wake an old session for a small message.

A session is one conversation with one agent. A request is one call to the
model. A token is the unit that models count text in. One token is a few
characters long.

## What we measured

These totals come from our own records, which are not in this repository, so a
reader cannot check them. We took every total on this page on December 31, 2026.
We give shares and ratios, and keep our own dollar amounts private. We compare
costs at the public list price of each token. With a subscription you pay a
fixed fee instead, and these prices show how one task compares with another.

### What one task cost

We recorded the cost of 78 cloud tasks that were finished, or still running, up
to December 28, 2026. [Claude Code](https://claude.com/product/claude-code)
reported each cost, including the cost of the reviewers and other helpers.

Half of the tasks cost between 0.6 and 1.6 times the middle cost (the median).
The most expensive task cost about 20 times the middle cost. A few large tasks
are a large part of the total.

### Where the money went

We looked at 61 sessions from December 27 and 28. Our strongest model, Claude
Opus, took 84% of their cost. Claude Haiku took 2%, and
our other models took the rest. The table splits the cost for
Opus into its parts.

| Part | Share |
|---|---|
| Reading the conversation again from the cache | 33% |
| Writing to the cache, in the main sessions | 32% |
| New output: text, commands, and hidden thinking | 21% |
| Writing to the cache, in helpers, mostly reviewers | 14% |

The cache is the model provider's copy of the text that you sent before. Reading
from the cache costs much less than sending the same text as new input. Writing
to the cache costs more than sending the text without a cache.

We then read the logs of the ten most expensive sessions. The logs do not show
output reliably, and do not reach the start of every session. The shares below
leave the output out.

| Part | Share |
|---|---|
| Reading the conversation again | 51% |
| New text that entered the conversation | 27% |
| Writing the whole conversation again after a pause of more than an hour | 15% |
| Other writing, mostly after the tool shortened the conversation | 7% |

- The median size of a conversation in those sessions was about 265,000 tokens.
- Files that the agent read were the largest source of text. Commands and notes
  that the agent wrote came next, then the output of checks and tests. We
  estimated tokens from the number of characters, so treat these as estimates.
- After a long pause, sessions wrote their whole conversation again. In most of
  those cases, a message from another agent woke the session.
- About 4% of all requests did nothing but ask whether a check had finished.

### The text that a session loads first

The first request of three sessions had between 104,000 and 105,000 tokens. The
log gives the parts as numbers of characters, so the tokens for each part are
estimates:

| Part of the start | Tokens, about |
|---|---|
| Descriptions of the tools that are always loaded | 38,000 |
| The general instructions of the tool, with the user's preferences | 22,000 |
| Connectors that the project never uses | 12,400 |
| List of skills | 6,700 |
| Facts about the project, mostly a list of file names | 4,700 |
| Descriptions of the other tools | 4,700 |
| Our own instructions: project instructions, `AGENTS.md`, and the memory index | 8,700 |
| List of helpers, the request, the date, and small notes | 7,300 |

After two to six requests, the same sessions held 125,000 to 182,000 tokens,
because each request read more rules and notes.

### How often our estimates were right

Before a task starts, a program of ours finds the earlier tasks with the same
type and model. If it finds at least five, it gives a range that should cover
eight of ten tasks. TODO: Publish the program that makes these estimates, so
that a reader can check the method and use it.

Of 36 tasks that had an estimate and a measured cost, 21 cost an amount inside
the range, 2 cost less, and 13 cost more. Our estimates are too low.

[A study](https://arxiv.org/abs/2604.22750) found that agents predict far too
few tokens for their own work. After the authors corrected for that, the
predictions were more accurate than estimates from past tasks. We have not tried
the authors' correction.

## Lower the cost with any tool

We picked these steps because the tables above show where the cost comes from.
We have not yet measured how much each step saves.

1. **Give each task a new session.** Write a short summary of where the work
   stands first, so that the new session does not have to work it out again.
2. **Do not wake a large session that has been idle.** After the cache expires,
   the next message pays for the whole conversation again. Give the next step to
   a new session instead.
3. **Put everything into one message.** Also ask the agent for one reply. Each
   message is another request with the whole conversation.
4. **Load less at the start.** Every request reads the start again. Turn off
   tools and connectors that the project never uses. Point the agent to the one
   section of a document that the work needs.
5. **Keep command output short.** Show only the lines that failed.
6. **Do not have the agent wait in a loop.** Let the tool tell the agent when a
   check finishes.
7. **Choose the model with a table.** See the table in [choose a
   model](choose-a-model.md). A cheap model can cost more than it seems if its
   price goes up with a long request. See the settings below.
8. **Let programs judge what they can.** A check that runs before a review can
   find some problems first, so that the work does not need a second review. See
   [the trials](trials.md).

Handing work to a new session at a fixed size would save little, by our
estimate. We replayed
the ten most expensive sessions. In the replay, each session handed its work to
a new session once it passed a fixed size. The numbers come from a simulation
that rests on guesses.

| Hand over above | Change in cost |
|---|---|
| 300,000 tokens | 6% less |
| 250,000 tokens | 2% less |
| 200,000 tokens | 13% more |

A new session reads so much at the start that handing over at a small size often
costs more than it saves.

### New work in a long session

The table above is about work that is not finished. If you have new work, you can
also choose between an old session and a new one. On January 1, 2027, we compared
what each of them pays to read its conversation again. We assumed that a new
session first reads 150,000 tokens, which is a guess. We left out the cost of a
handoff note. The cache can last an hour or five minutes. A write for an hour
costs more than a write for five minutes, so the table has a column for each
length.

The old session costs more if it has over this many tokens:

| Steps of the new work | The cache lasts an hour | The cache lasts five minutes |
|---|---|---|
| 40 | 220,000 | 190,000 |
| 120 | 170,000 | 160,000 |
| 300 | 160,000 | 160,000 |

For this reason, our [plugin](plugin/README.md#new-work-goes-to-a-new-thread)
asks before new work goes to a session with more than 200,000 tokens. If the old
session has been idle for longer than the cache lasts, a new session is cheaper
if the old session has more than 150,000 tokens.

## Claude settings

These settings are for [Claude Code](https://claude.com/product/claude-code).
Each setting has a link to its documentation. We checked the links on December
31, 2026. We have not tried every setting in this list.

### Model and effort

| Setting | Effect |
|---|---|
| [`/model`, `--model`, or the `model` setting](https://code.claude.com/docs/en/model-config#setting-your-model) | Chooses the model of the session. |
| [`model` in a helper's file, or `CLAUDE_CODE_SUBAGENT_MODEL`](https://code.claude.com/docs/en/sub-agents#choose-a-model) | Gives helpers a cheaper model than the main session. The variable alone does not change the built-in Explore and Plan helpers. |
| [`/effort`, `effortLevel`, `CLAUDE_CODE_EFFORT_LEVEL`, or `effort` in a helper's file](https://code.claude.com/docs/en/model-config#adjust-effort-level) | Sets how much hidden text the model writes before an answer. Hidden thinking is billed as output. The page lists where each key works. For newer models, Claude Code ignores a top-level `effortLevel` in your user settings. |

[The price list](https://platform.claude.com/docs/en/about-claude/pricing) has
one rule that is easy to miss. Claude Haiku 5.5 costs five times as much for a
request that is longer than 100,000 tokens. Two of our reviews by Haiku grew to
about 130,000 and 140,000 tokens.

### The cache

| Setting | Effect |
|---|---|
| [`promptCacheTtl` and `subagentPromptCacheTtl`](https://code.claude.com/docs/en/prompt-caching#choose-the-ttl-yourself) | Choose how long the cache lasts: 5 minutes or 1 hour. A write for 1 hour costs more than a write for 5 minutes. |
| [What clears the cache](https://code.claude.com/docs/en/prompt-caching#actions-that-invalidate-the-cache) | A change of model makes the next request pay for the whole conversation again. On older models, a change of effort does the same. |
| [`crossSessionInbound`](https://code.claude.com/docs/en/settings-reference#crosssessioninbound) | With `hold`, messages from your other sessions do not wake this one. |

If you use a subscription and are within its limit, the main session keeps its
cache for an hour. API keys and usage that you pay for beyond your plan get five
minutes by default. Most helper requests also get five minutes.

### The size of the conversation

| Setting | Effect |
|---|---|
| [`/usage`](https://code.claude.com/docs/en/costs#using-the-usage-command) and [the status line](https://code.claude.com/docs/en/statusline) | Show what the session has used. |
| [`/context`](https://code.claude.com/docs/en/context-window#check-your-own-session) | Shows what fills the conversation. |
| [`/clear` and `/compact`](https://code.claude.com/docs/en/costs#manage-context-proactively) | `/clear` starts again. `/compact` replaces the conversation with a summary. Writing the summary is itself a large request. |
| [`/autocompact`, `autoCompactWindow`, or `CLAUDE_CODE_AUTO_COMPACT_WINDOW`](https://code.claude.com/docs/en/model-config#set-the-auto-compact-window) | Set the size at which Claude Code writes the summary by itself. Threads of a project on claude.ai keep their own size. |

### Text that loads at the start

| Setting | Effect |
|---|---|
| [Connectors on claude.ai](https://claude.ai/customize/connectors) | Turn off a connector that you never use. Your other chats lose it too. |
| [`/mcp`, and `disableClaudeAiConnectors`](https://code.claude.com/docs/en/mcp#disable-claude-ai-connectors) | On your own computer, turn servers and connectors off for a project. A cloud session still receives its connectors. |
| [MCP tool search](https://code.claude.com/docs/en/mcp#scale-with-mcp-tool-search), for servers of the [Model Context Protocol](https://modelcontextprotocol.io/) | On by default in most setups. It loads the description of a tool only when the agent needs it. |
| [A short `CLAUDE.md`](https://code.claude.com/docs/en/memory) and [rules for paths](https://code.claude.com/docs/en/memory#path-specific-rules) | The documentation asks for fewer than 200 lines. A rule with `paths` loads only when the agent works on such a file. |
| [`skillOverrides` and `disableBundledSkills`](https://code.claude.com/docs/en/skills#override-skill-visibility-from-settings) | Hide skills that you never use. |

### Output

| Setting | Effect |
|---|---|
| [`BASH_MAX_OUTPUT_LENGTH` and `MAX_MCP_OUTPUT_TOKENS`](https://code.claude.com/docs/en/env-vars) | Cap what a command or a tool puts into the conversation. |
| [A hook that filters test output](https://code.claude.com/docs/en/costs#offload-processing-to-hooks-and-skills) | The example in the documentation keeps the last 100 lines, so it can cut off an earlier failure. |

## Limits

- Our numbers cover a few days of one project, mostly in cloud sessions. Work on
  our own computers is missing.
- The tokens of each part are estimates from the number of characters. Claude
  Code reported the costs and the sizes of the requests.
- Prices and settings change. Check the linked pages before you rely on them.
