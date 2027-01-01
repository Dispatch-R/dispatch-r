# Trials: what helped and what did not

Other names for this: experiments, lessons learned, process changes, ablation.

Every change to the way our agents work is a trial. A trial has a start, one
number to watch, and an end. If the idea clearly failed, an agent may end the
trial and remove the idea. In every other case, the project's owner decides to
keep the idea, change it, or remove it.

## Run a trial

1. Write down the name of the idea, the day the trial starts, and what you will
   count. Count what the idea catches, how often it is wrong, or what it costs.
2. Before you turn the idea on, try it on old work if you can. Look at what the
   idea would have caught. Then look at what it would have missed.
3. Change one thing at a time. Otherwise, you cannot tell which change helped.
4. If the project gets 50 changes within two weeks, stop the trial at the 50th
   change. If the project gets fewer changes, stop the trial after two weeks.
5. Compare your count with the count from before the trial. If the idea did not
   help, end the trial and remove the idea. If you cannot tell, write "not
   known".

An agent never removes a check, a review, or a rule that was there before the
trial. Only the owner can decide to do that.

## Trials that are running

The list has only trials of the way our agents work. We last edited it on
January 1, 2027. No trial on the list has ended.

| Trial | Started | What we count | Result |
|---|---|---|---|
| Write a [retro](retros.md) for each pull request | December 25 (we count from December 26) | Failed checks and findings for every 100 pull requests | not known |
| Write the retro when the pull request opens | December 27 | Merged pull requests without a finished retro | not known |
| [Choose the model](choose-a-model.md) from a table | December 27 | The cost of each accepted pull request | not known |
| [Check the quotes](../docs/process/review.md) of a reviewer | December 28 | Wrong quotes, and right quotes that the script reported | not known |
| [Leave a short note](retros.md#leave-a-note-for-other-agents) that a program shows to other agents when they do similar work | December 28 | Problems that notes prevented in each pull request, and times that a note misled an agent | not known |
| Have each reviewer [list every possible problem](../docs/process/review.md#the-brief) and name each problem that is not reported | December 31 | The share of changes in which the third reviewer still finds a problem that matters. Before the trial, the third reviewer found such a problem in 33 of 76 changes from December 28 to 30, 2026. A reader cannot check this number, because we counted it from our private notes | not known |
| Give each reviewer a list of the [findings that the owner rejected](../docs/process/rejected-findings.md) | December 31 | How many times a reviewer reported a problem that was already on the list. We also count reports that named an entry about a different problem. The list was empty when the trial started | not known |
| Ask an agent whether a message to a [long thread](plugin/README.md#new-work-goes-to-a-new-thread) has new work | January 1 | The share of refused messages that an agent sent again within 10 minutes | not known |

## Ideas that we changed or dropped

These results come from our private notes. A reader cannot check them.

- **Read the comments again until every sentence passes.** A new agent read the
  comments of a change and marked unclear sentences. The author rewrote those
  sentences. Then another new agent read the comments. Each new reader marked
  more sentences, and the work never ended. We have stopped after two readers
  since December 25, 2026. The author decides what to do with the sentences that
  are still marked. The reviewer looks at each decision.
- **Write the retro after the merge.** By the time of the merge, the agent's
  session was old. Loading an old session again is expensive. The page about
  [retros](retros.md) has the details.
- **Review first, and run the checks later.** The checks often found problems
  after the review. The change then needed another review. We ran 553 reviews up
  to December 27, 2026. In 169 of them, a step of the review ran again on work
  that had already been through that step. Some of these repeats happened
  because a check ran late. Many others happened because a reviewer had found a
  real problem. Now a command, `scripts/run-checks.sh`, runs most of the checks
  before a review.

## Limits

- Few trials have a fair comparison. The count in a trial can also change
  because the work changes from week to week.
- An agent writes this page. The agent can overlook a failure, or make a failure
  sound smaller than it was.
