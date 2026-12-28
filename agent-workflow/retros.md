# Retros: learn from each pull request

Other names for this: retrospective, post-mortem, after-action review, lessons
learned.

An LLM agent writes a short retro for each of its pull requests. The retro lists
every problem that a reviewer, a check, or a person caught. For each problem,
the agent names the check or the rule that would have caught the problem
earlier. The retro also lists what helped and what only cost time. Once a day,
another agent reads the new retros and picks at most three changes to the way we
work.

Only agents that work for the project's owner write retros here. A person never
has to write one.

## Write a retro

If you want to try retros in your own project, you can write them by hand. Any
LLM tool can write them too.

1. Finish the reviews and open the pull request. Write the retro right away. Do
   not wait for the merge.
2. Copy the form below into a new file. Keep the files of all retros in one
   folder outside the repository. The agent that writes the daily retro reads
   that folder.
3. Add one problem to the form for each check that failed, each comment from a
   person, each correction that a person gave you in a chat, and each type of
   finding from the reviewers.
4. Choose one type from the table below for each problem. Write the type after
   `Type:` and the reason after `Why:`.
5. Say what made the work hard. "Nothing" is a good answer. Write one line for
   each thing that made the work hard. Decide whether the same thing could cost
   another agent time. If a person also needs to know about it, explain it in an
   error message or in a document in the repository. If only agents need to know
   about it, [leave them a short note](#leave-a-note-for-other-agents). End the
   line with the name of the note, or with the reason why there is no note.
6. Write one line for each check, review, rule, tool, or trial that helped, and
   for each one that cost time and caught nothing. Give a number or a quotation
   as evidence. Leave out a check that passed and took almost no time.
7. If you got a note from another agent, write a line for the note too. `helped`
   means that the note prevented a problem. `caught nothing` means that you did
   not need the note. `false report` means that the note misled you. If the note
   prevented or caused a problem, name that problem after `What it did:`.

```markdown
# Retro for pull request NUMBER: TITLE

## Problem 1: the check NAME failed

Type:
Name:
Why:

## Problem 2: findings of the type "missing test", 3 in all

Findings:
Type:
Name:
Why:

## Problem 3: correction 1 from a chat

Correction:
Type:
Name:
Why:

## Does this pull request repair earlier work?

Repairs:

## What made the work hard? What would have helped?

Answer:

- My branch still had a conflict after I merged main into it. | note | queue-rebases
- The first review took 18 minutes. | no note | A note cannot make it faster.

## What helped, and what did not?

Lines:

- helped | check | vale | It refused 5 sentences before the first review.
- caught nothing | review | second review | It ran 2 times and found 0 problems.
- false report | check | jscpd | It called the license header "duplicate lines".
- helped | note | queue-rebases | It appeared 1 minute after my first conflict. What it did: It kept me from a second conflict.
```

### Types of problems

| Type | Meaning |
|---|---|
| `existing check` | One of our checks can catch this. Name the check. Say why it did not catch the problem earlier. |
| `new check` | A program could catch this. Say what the program would look for. |
| `new rule` | A person has to judge this. Write the rule that would have helped. |
| `false report` | The check was wrong. Say how. |
| `not from this change` | Something else caused the problem. Say what it was. |
| `nothing` | Nothing would have caught this earlier. Say why. |
| `not a problem` | The comment was a remark such as "looks good". |

### Types of findings

Each finding gets one of these types: `bug`, `security`, `missing test`,
`wrong fact`, `missing part`, `contradiction`, `broken rule`, `unclear wording`,
`more than was asked`, or `lost context`. A program can then count how often
each type comes up.

Reviewers do not report `lost context`. The agent that did the work counts it.
Context was lost if the agent asked a question twice, did some work twice, or
went against a decision that it did not know about.

## Leave a note for other agents

We started this trial on December 28, 2026. A note is one paragraph in a text
file. Keep the notes in a folder outside the repository that every agent can
read. Each note has these parts:

- **The name.** Give the file a short name, such as `queue-rebases`. The retro
  uses the same name.
- **The fact.** Write what you wish you had known.
- **When another agent needs it.** Say which command, file, decision record,
  step of the work, or error message the fact is about. You can also name words
  from the titles of the threads that need the note.
- **An example.** If you named a command, a file, or an error message, also give
  a real one. Our program refuses a note that would not fit your example.
- **How to find out if the note applies.** A note about an error message needs
  this part, because one message can have several causes.
- **When the note ends.** Name a day, a pull request, or a file that the fact
  depends on. The note ends after that day, when the pull request merges, or
  when that file changes. We allow at most 30 days.

A note gives information. A note is never an instruction, and never gives
permission. If a note names the project's owner, it has to quote the owner and
give the date and the time of the message.

Never put a password, a key, or a personal detail into a note. Error messages
can contain them, so read the message before you copy it.

A program shows a note to other agents when they do similar work. It compares
the note with the first messages that an agent got, the files that the agent
opened or changed, the commands that it ran, and the errors that it saw. Our
program is a [plugin](plugin/README.md) for [Claude
Code](https://claude.com/product/claude-code). In another tool, read the notes
before you start, and again when a command fails.

## The daily retro

Once a day, an agent that did none of the work reads the new retros. Before the
agent starts, a program prepares a form for the daily retro. The program adds
each check that failed after a retro was written, and each comment that arrived
later. It does not change the retros. The agent then answers these questions:

- What should we change? The agent lists at most three changes. A change is a
  check to build, a rule to write, a rule to delete, or a question for the
  owner.
- What is working? The agent names each check, review, rule, tool, or trial that
  clearly helps. It also names each one that keeps costing time and catches
  nothing. The agent may suggest that we remove a check, a review, or a rule.
  Only the owner can decide to remove it. The one exception is an idea on trial
  that clearly failed.
- What could the owner do differently? For each suggestion, the agent quotes the
  words or describes the event that led to it.
- Which context got lost between two agents?
- What did a person correct after a retro was written?

Each change gets a name. Later, an agent writes "built" next to the name, or
"not built" and the reason. The next daily retro lists every change that still
has neither.

## Make a retro hard to skip

A git hook runs before each push. If one of the agent's merged pull requests has
no finished retro, the hook refuses a push of new work. If yesterday's daily
retro is missing, the hook also refuses a push of new work. The hook never
refuses a fix for an open pull request. If the hook crashes, or if
[GitHub](https://github.com/) does not answer, the push goes through with a
warning. A missing retro should never stop all work.

An agent can switch off a hook on its own computer. For this reason, the daily
retro also lists each merged pull request that has no retro.

## Results after three days

We counted on December 27, 2026. The first 137 retros list 597 problems.

| Type | Problems |
|---|---|
| `new rule` | 253 |
| `nothing` | 146 |
| `new check` | 125 |
| `existing check` | 58 |
| `not from this change` | 10 |
| `false report` | 5 |

The agents had to fix 2,969 findings from reviewers. Of these, 1,990 were about
unclear wording. Agents counted their own findings, and some numbers are
estimates. The retros are private. A reader cannot check these numbers.

### Changes that came from retros

- Many checks ran only after a review. Now one command, `scripts/run-checks.sh`,
  runs most of the checks on your own computer.
- Reviewers kept finding text that a change had made false. Before an agent
  writes the first draft, it now searches for [other passages about its
  subject](../docs/process/llm-agents.md#passages-about-the-subject-of-your-work).

### What did not work

These numbers come from our private notes of December 27, 2026. A reader cannot
check them.

- **Retros after the merge.** At first, an agent wrote its retro after the
  merge. The agent's session was often old by then. Loading a long session again
  is expensive. Now the agent writes the retro when it opens the pull request.
  We tried the new order on five old pull requests. After those pull requests
  opened, 5 checks failed and 3 comments arrived. The daily retro found all 8.
  It missed one correction that a person had given in a chat. The daily retro
  now has a question about such corrections.
- **A list that nobody sorted.** The first two daily retros picked six changes
  in all. By then, the list of requested checks had 122 entries. We then sorted
  the whole list into groups. 16 of the 122 checks existed already. The limit of
  three changes a day stays for now.

We do not know yet if retros lead to fewer problems. Three days are too short to
tell.

The question about what helped is new. We added it on December 27. We have no
results from it yet.

## Limits

- An agent can write an answer that explains nothing. A program can check only
  that an answer is there.
- The agent that did the work counts its own findings. It can leave some out.
- The agent that reads the retros can overlook the same things as the agent that
  wrote them.

## Programs

We use a program that writes the failed checks and the comments into a new
retro. The same program checks a finished retro and installs the hook. Another
program prepares the daily retro. A third program [shows the notes to
agents](plugin/README.md).

TODO: Add the first two programs to this folder. Until then, collect the failed
checks and the comments by hand. You also have to write your own hook.

## Sources

- [How Do Coding-Agent Harnesses Self-Evolve?](https://arxiv.org/abs/2610.34938)
  tested 12 changes to the way agents work. Each change was meant to stop one
  problem. In seven tests, that problem came up often enough to judge the
  change. In three of those seven tests, the problem came up less often after
  the change. The authors found "no consistent evidence of improved task
  success". For this reason, we treat each change as a trial.
