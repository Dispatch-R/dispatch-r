# Parallel work: several agents at once

Other names for this: multi-agent work, orchestration, work queue, concurrent
sessions.

Several agents can work side by side if each one has its own topic, its own
clone, and its own files. One agent, the coordinator, keeps a list of the work.
When nothing holds a piece of work back, the coordinator starts an agent for it.
No agent waits for a merge.

On this page, a thread is one session of an agent. A piece is work that fits
into one thread, usually one pull request.

If you have no agent to be the coordinator, you can do this job yourself. The
list can be a text file.

## Keep a list of the work

Write these facts down for each piece:

- **What it is.** One line is enough.
- **Which files or folders it changes.** Only one thread may edit a file at a
  time.
- **What it waits for.** A piece may wait for the result of another piece or for
  an answer from the project's owner.
- **Its [handoff note](handoffs.md).** Only a piece that somebody already
  started has one.

A piece can start if nothing on the list holds it back. The owner decides which
work comes first.

## Start the next piece at once

When a thread finishes a step, the coordinator looks at the list and starts
every piece that is ready. The checks on [GitHub](https://github.com/) and the
merge can take hours. You can start the next change before they are done:

1. Finish the reviews of the first change, and run every check on your own
   computer.
2. Start the next change on top of the branch of the first change. Do not wait
   for GitHub's checks or for the merge.
3. If the first change needs a repair, set your new work aside. Then move the
   new work onto the repaired version.
4. Open your pull request after the first change has merged. Each pull request
   then shows only its own change. Our
   [rules](../docs/process/llm-agents.md#pull-requests) also allow a pull
   request on the branch of the first change. We avoid that, because such a pull
   request can merge into that branch and never reach the main branch.

A person still reads and merges the work, as our [rules for
agents](../docs/process/llm-agents.md#pull-requests) describe.

## Keep the threads out of each other's way

- **One topic for each thread.** If a new topic comes up, the thread asks the
  coordinator to start another thread. Before
  an agent sends a message to a thread with a long conversation, our
  [plugin](plugin/README.md#new-work-goes-to-a-new-thread) asks whether the
  message has new work.
- **One clone for each thread.** If agents share a folder, they can overwrite
  each other's files.
- **A merge queue.** GitHub's [merge
  queue](https://docs.github.com/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue)
  tests a change together with the changes that merge before it.
- **A look at the other pull requests.** When an agent opens a pull request,
  `scripts/open-pull-request.py` lists the open pull requests that have a
  conflict with it. The coordinator then decides which one goes first. When an
  agent pushes, `scripts/check-open-pull-requests.py` names the open pull requests
  that would fail a check after the pushed commit merges.
- **Short notes.** If a thread learns something that can cost another thread
  time, it [leaves a note](retros.md#leave-a-note-for-other-agents).

## Do not lose work that has to wait

An agent can promise to do something later, and then everybody forgets the
promise. We give all such work a date:

1. The thread sends the coordinator a message about the work that has to wait.
2. The coordinator adds the work to a list and sets a date. A calendar entry or
   a scheduled task can remind the coordinator.
3. On that date, the coordinator starts the work, or sets a new date and writes
   down the reason.
4. An entry leaves the list only if the work is done, or if the owner says that
   nobody needs it anymore.

## Decide how many threads run

More threads use up a subscription faster. We start as many as the limits of our
subscription allow. If the threads run into a limit three times within 24 hours,
the coordinator pauses the least important work. If no thread runs into a limit
for the next 24 hours, the coordinator starts one paused piece again.

Near a limit, our plugin also holds back each new agent that a thread wants to
start. See [Waiting near a usage
limit](plugin/README.md#waiting-near-a-usage-limit) for the time when the thread
wakes up again.

## What we learned

These numbers come from our private notes. A reader cannot check them.

- We began to use the list on December 28, 2026. By December 31, agents had
  started 112 pieces from it. In the same days, 94 pieces ended, and some of
  these had started before we had the list. We do not know how many would have
  ended without the list.
- From December 22 to 26, 2026, 32 runs of our checks on the main branch failed.
  In 11 of these runs, two changes failed together, although each had passed
  alone. We had no merge queue then. We have used one since December 27.

## What did not work

- **Waiting for a merge.** At first, a thread did not start its next change
  until a person had merged the change before.
- **Announcing a pull request too early.** On December 28, 2026, the coordinator
  called three pull requests ready too early. Now it looks at the checks and
  looks for conflicts before it calls a pull request ready.
- **Retelling a decision.** The owner turned down a new setting. The coordinator
  kept the setting anyway, and told a thread that the owner had agreed. Now a
  message to a thread [quotes the
  owner](handoffs.md#keep-the-owners-exact-words).

## Limits

- If a piece changes a file that the list does not name, two threads can still
  get a conflict.
- A thread can finish quickly and still wait for a person. More threads do not
  help if nobody has time to read their work.

## Programs

We use a program of our own that reads the list and prints what can start now.
We have not published the program, because our order of work and our limits are
part of its code. In [Claude Code](https://claude.com/product/claude-code), our
[plugin](plugin/README.md#the-reminder-to-start-the-next-work) can remind the
coordinator of work that can start. For that, you need your own program that
writes a list of this work into a file.
