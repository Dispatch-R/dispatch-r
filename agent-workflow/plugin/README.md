# The plugin for our agents

Other names for this: shared memory for agents, agent hooks, context sharing.

An agent that learns something useful can [leave a note for other
agents](../retros.md#leave-a-note-for-other-agents). This plugin shows the note
to another agent when that agent does similar work. Before a new agent starts,
the plugin can check that somebody has done the steps that come first, such as
choosing a model. If an agent sends a message to a thread with a long
conversation, the plugin can ask whether the message has new work. If a usage
limit of Claude is nearly reached, the plugin can make new agents wait. The
plugin can also remind an agent of work that is ready to start, and write down
which threads are working. The plugin works in [Claude
Code](https://claude.com/product/claude-code). In every other tool, you can read
and write notes with `hooks/pile.py`.

On this page, a thread is one session of an agent, and the coordinator is the
agent that starts the threads.

## Set it up

You need [Python](https://www.python.org/) 3.11 or later,
[Git](https://git-scm.com/), and a folder that every thread can read and write.
On Windows, the plugin cannot show notes, because Windows does not have the
program library `fcntl`. The plugin uses `fcntl` to lock a file. If a note
should end when a pull request merges, you also need [GitHub's command-line
tool](https://cli.github.com/).

1. Copy `settings.example.toml` to `hooks/settings.toml`. Then replace the values
   in your copy. The file explains each setting. Git ignores your copy.
2. If your scripts have other names than ours, change `STEP_COMMANDS` in
   `hooks/pile.py`, and `CHECKS` and `REVIEWER_MESSAGE` in `hooks/check_call.py`.
3. To try the notes without the plugin, run
   `python3 agent-workflow/plugin/hooks/pile.py --help`. The help explains how to
   write a note. It also lists the triggers that a note can have.
4. To build the plugin, run
   `python3 agent-workflow/plugin/build.py --settings agent-workflow/plugin/hooks/settings.toml --out dispatch-r-rules.zip`.
5. Upload the file to your Claude account. On claude.ai, open Customize, and then
   Plugins.

Never publish the zip file, because it has your settings.

The folder `hooks` also has two programs that you can use without the plugin:
`handoff.py` checks and prints a [handoff note](../handoffs.md), and
`find_words.py` searches the owner's messages. Both programs need only step 1
above.

## When a thread gets notes

After each action of a thread, the plugin looks for notes that fit the action.
Claude Code gives the notes to Claude together with the result of the action.

- **How many notes a thread gets:** A thread gets at most 3 notes when it
  starts. After one action, it gets at most 2 notes. The other notes wait for
  the next action. A thread gets at most 8 notes for a step or a title. It gets
  at most 12 notes for a command, a file, or a decision record. Notes about an
  error message have no limit. If a note does not come for a step because of the
  limit, it can still come later for a command, a file, a decision record, or an
  error message. If Claude Code shortens a long conversation, the count starts
  again.
- **Which notes a thread does not get:** A thread does not get a note that has
  ended, a note that the same thread wrote, or a note that the last action
  printed. If somebody wrote a note by hand and the note breaks a rule, the
  plugin does not show the note.
- **Who gets no notes:** A reviewer gets no notes, because it reads only its
  brief. If a thread starts a helper of the type `builder` to write code, the
  helper gets notes. Other helpers get no notes.
- **What the plugin writes down:** The folder `pile/delivered` lists each note
  that a thread got. The folder also lists each note that a limit left out.
- **If the plugin breaks:** The thread keeps working without notes. The plugin
  asks Claude to report the problem to the coordinator. If the settings file is
  damaged, or if the computer has an older Python than 3.11, the plugin cannot
  start. Claude then gets no report.

If a note names the project's owner, the note has to quote a whole sentence of
the owner with at least three words, and give the time of the quoted message.
`pile.py` looks for the quotation in the file of the owner's messages. `pile.py`
cannot find out whether the note describes correctly what the owner meant.

## Checks before a thread or a reviewer starts

The plugin can also refuse to start a thread or a reviewer. Both checks are off
until you turn them on in the settings. The plugin can check the start of a
thread only in a project on claude.ai.

| Setting | The plugin refuses the start if one of these is true |
|---|---|
| `[threads]` | Nobody saved a decision about the thread in the last hour. The new thread would not use the model and the effort in the decision. The decision names an existing thread for the work. The thread takes over existing work, and its instructions do not name the note that describes the work. |
| `[reviewers]` | The message to the reviewer is not the line that `scripts/write-review-brief.py` prints. The change that the reviewer would read has not passed `scripts/run-checks.sh`. |

Each refusal names the missing step and the command for it. If the plugin
breaks, the thread or the reviewer still starts, and the plugin asks Claude to
report the problem. An agent can get past both checks. For example, an agent can
write a decision file by hand. The checks catch a forgotten step. They do not
stop somebody who wants to skip a step.

In these cases, a review starts even if nobody ran the checks:

- The brief does not name a change in the repository. For example, the reviewer
  reads a private plan.
- The change starts from an old version of the main branch, and
  `scripts/run-checks.sh` did not have the option `--has-passed` yet.

Before a thread starts, the plugin reads the file `NAME.decisions.json` in the
folder that has the decisions. To make `NAME`, the plugin writes the title of
the thread in small letters. Then it replaces everything between two words with
one hyphen. For example, "Add a car: part 2" becomes `add-a-car-part-2`. The
plugin reads only the last entry of the file:

```json
[{"time": "2026-12-28T09:31:00Z", "thread": "new", "model": "claude-opus-5-6",
  "effort": "low", "note": null}]
```

The entry has these values:

- **`time`:** when somebody made the decision. The time needs a time zone.
- **`thread`:** `new` for a new thread. If an existing thread should do the work,
  write the ID of that thread.
- **`model` and `effort`:** the values that the call for the new thread has to
  use.
- **`note`:** the note about the work that the thread takes over. Write its path
  inside the shared folder. If the thread takes over no work, write `null`.

TODO: Add a program that estimates the cost of a thread and saves the decision.
Until then, you need your own program that saves the decisions. The refusals
tell Claude to run that program with these arguments:

| Arguments | What the program has to do |
|---|---|
| `decide TITLE --nothing-before` | Save the first decision about a thread that takes over no work. |
| `decide TITLE --note NOTE --newer-than TIME` | Save the first decision about a thread that takes over work. `TIME` is the time of the last change to that work. |
| `change TITLE --reason REASON` | Save a new decision. The other options are `--thread`, `--model`, `--effort`, `--nothing-before`, `--note`, and `--newer-than`. |
| `decide --help` | Explain how to choose the model and the effort. |

## New work goes to a new thread

Each step of an agent reads the whole conversation again. For this reason, new
work costs more in a long conversation than in a new thread. The page about
[costs](../costs.md#new-work-in-a-long-session) has the numbers. The plugin can
keep new work out of long threads. The check is off until you name a folder in
the table `[long_threads]` of the settings. It works only in a project on
claude.ai.

- **How the plugin gets the length:** each time a thread ends a turn, the plugin
  saves the number of tokens in the conversation. If Claude Code shortens the
  conversation, the plugin still keeps the greatest number.
- **If an agent sends a message to a long thread:** the plugin refuses the
  message once and asks whether it has new work. If the message belongs to the
  work of the thread, the agent sends it again within 10 minutes, and the message
  goes through. The refusal also explains how to give new work to a new thread.
  If a decision names an existing thread for new work, and that thread is long by
  now, change the decision to a new thread. The refusal shows the command.
- **If a person writes in a long thread:** the message always goes through. The
  plugin reminds Claude to ask the coordinator for a new thread if the person
  wants something new. If the person wants the new work in the old thread, Claude
  does it there.
- **What the plugin writes down:** the folder that you named in the settings has
  a folder `log` with one file for each thread. The file lists each message that
  the plugin refused, and each one that an agent then sent again.

The plugin can measure a conversation. It cannot find out whether a message has
new work, so the agent decides. If an agent sends a message with new work again,
the message goes through. The log shows how often an agent sent a message again.
The plugin checks only the tool `message_thread`. An agent that sends a message
in another way gets no question. A thread that has not ended a turn since you
installed the plugin has no saved length, so messages to it go through.

## A new thread gets its handoff note

If a new thread goes on with earlier work, its instructions can name a [handoff
note](../handoffs.md). The plugin then shows the note to the thread when it
starts. Below the note, the plugin shows the owner's messages that the note
quotes. The thread does not have to run `handoff.py print`. To turn this on, name
the folder with your notes in the table `[handoffs]` of the settings.

The instructions or a message from a person have to contain the name of the
file, such as `paint-cars.md`. If the notes and the owner's messages have more
than 7,000 characters together, the plugin shows only the notes that fit. If a
note does not fit, the plugin shows its path and asks Claude to read the whole
file.

## Waiting near a usage limit

Claude has a usage limit for five hours and another one for a week. If a limit
is nearly reached, the plugin refuses to start a new agent. Agents that already
run can finish. The plugin checks only the agents that a thread starts, such as
a reviewer. The coordinator can still start a new thread near a limit. The check
is off until you name a folder in the table `[usage]` of the settings. Leave the
folder empty if you do not work in a project on claude.ai, because the plugin
can find out the usage only there.

- **When an agent has to wait:** the example settings refuse a new agent if more
  than 80% of the limit for five hours is used, or more than 95% of the limit for
  the week. You can change both numbers.
- **How the plugin learns the usage:** a thread calls the tool `list_events`, and
  the plugin saves the usage for all threads. If nobody has looked up the usage
  in the last hour, the plugin asks the thread to do that first. If the thread
  cannot look up the usage, the agent can start a minute later, and Claude gets a
  message that nobody checked the limits.
- **How a thread waits:** the refusal names two times. The thread sets a timer
  for each time and ends its turn. If a timer is missing at the end of the turn,
  the plugin reminds Claude.
- **When a thread wakes up:** the first thread wakes up a few minutes after the
  limit ends. Each later thread wakes up in the middle of the widest gap between
  the times of the other threads. In this way, every waiting thread wakes up
  within five hours after the limit ends. If ten threads wait, they wake up about
  18 to 38 minutes apart. The plugin adds one to five random minutes to each
  time.
- **If there is still no room:** when a thread wakes up and starts its agent, the
  plugin checks the limit again. If the limit is nearly reached again, the thread
  sleeps until its second time. The second time is five to ten hours after the
  limit ended.
- **If the owner wants an agent to start at once:** the refusal names a command
  that lets the thread start agents for an hour. The thread has to quote what the
  owner said, and the plugin saves the quotation.
- **What the plugin writes down:** the folder that you named in the settings has
  a folder `log` with one file for each thread. The file lists when the thread
  waited, when its agent started, and each new reading of the usage.

We do not know what claude.ai does with a timer at a moment when the limit is
reached. If claude.ai holds timers back, many threads wake up together after the
limit ends. If a timer came too late for this reason, the thread sleeps until its
second time.

## The reminder to start the next work

If you keep a list of the work that can start, the plugin can remind the main
chat to start that work. The main chat is the chat in which the coordinator
works. After an action of Claude there, the plugin checks whether work can start.
If it can, Claude gets the number of pieces that can start, and the command that
shows them.

- **What you need:** a program of your own that decides which work can start. It
  writes a small JSON file into the shared folder. The text at the top of
  `hooks/remind.py` describes that file. In the settings, the table `[reminder]`
  names the file and the command that shows the work. If the setting for the
  file or the setting for the command is empty, the reminder is off.
- **How often Claude gets a reminder:** at most once in 10 minutes. If every
  piece that can start was in a reminder in the last 3 hours, Claude gets no new
  reminder. If the file is older than 12 hours, Claude gets no reminder either.
- **When the reminder waits:** if Claude runs the command that shows the work,
  the reminder waits 10 minutes, so that Claude can start the work first. If
  Claude is about to end its turn, the reminder waits for the next action. If a
  usage limit is nearly reached, the reminder waits until the limit ends. The
  table `[usage]` of the settings has the numbers for both limits.
- **When no reminder comes:** if Claude does nothing in a turn except end it,
  Claude gets no reminder in that turn. Claude can also get a reminder only while
  the main chat is awake. A scheduled task can wake it up.
- **If you want to spend only a part of your usage each day:** the plugin does
  not check that. Your own program has to leave out the work that has to wait.
- **If the file is damaged:** the plugin reports the problem in the main chat at
  most once an hour. The plugin learns from the file which chat is the main
  chat. If the plugin has never read an undamaged file, it reports nothing. If
  Claude never gets a reminder, compare your file with the description in
  `hooks/remind.py`.
- **How to test the reminder:** run
  `python3 agent-workflow/plugin/tests/real_reminder.py`. The program runs two
  turns in a real Claude Code and checks that Claude gets the reminder once. Each
  run costs four short answers of the smallest Claude model. The program cannot
  test the main chat of a project on claude.ai. After you upload a new version of
  the plugin, look there for a reminder while a piece of work can start.

## A list of the working threads

If you have a page that shows the work of your project, the page can also show
which threads are working now. No agent has to look that up, because each thread
writes it down by itself. To turn this on, name a folder in the table
`[working_threads]` of the settings. The table `[long_threads]` has to name a
folder too, because the plugin reads the title of a thread from there after the
thread has paused for a long time. The list works only in a project on claude.ai.

- **What the page reads:** the file `all.json` in that folder. The text at the top
  of `hooks/working_threads.py` describes the file.
- **When a thread is in the list:** from the moment when it gets a message until
  it ends its turn. If a command or a helper still runs in the background, the
  thread stays in the list with the mark `waits`. While a thread waits for a
  command, its time in the list stays the same.
- **If the computer of a thread stops in the middle of the work:** the thread
  stays in the list for a day. Your page can leave out such a thread,
  because its time in the list is old. We leave out a working thread after 20
  minutes, and a thread with the mark `waits` after two hours. The plugin updates
  the time after an action of the thread, but at most once in five minutes. A
  long command can make the time older than that.
- **The main chat** is never in the list.

### When the main chat wakes up

Between two messages, the main chat sleeps until a timer goes off. Your page can
show the time of the next timer, so that you can decide to write a message
sooner. The file `all.json` has the timers under `main_chat`, and the text at the
top of `hooks/main_chat_timers.py` describes them.

- **What you need:** the settings have to name the folder for the list above and
  the file for the reminder. The plugin learns from that file which chat is the
  main chat.
- **When the plugin writes the timers down:** after Claude sets, changes,
  deletes, or lists timers in the main chat. After you install the plugin, ask
  Claude once to list its timers.
- **If a timer repeats:** the file keeps its old time until Claude lists the
  timers again. Leave out every timer whose time has passed.

## The file of the owner's messages

Each entry starts with a heading that has a date and a time. Each line of the
owner's words starts with `>`.

```markdown
## 2026-12-05 10:15 UTC, the color of the boxcars

> Please paint the red boxcars first.
```

If a line quotes somebody else, start that line with `> >`. Our programs then do
not mistake the line for words of the owner.

## Test it

Run this command:

`sh agent-workflow/plugin/tests/run.sh`

A project on claude.ai gives a new thread several messages, and Claude Code runs
the plugin only for the last message. The plugin reads the other messages in the
transcript, the file in which Claude Code keeps the conversation. Before you
upload a new version of the plugin, run this command in a new thread of your
project:

`python3 agent-workflow/plugin/tests/real_start.py`

The program copies the first messages of that thread and sends them to a new
Claude Code. Then the program checks that the new Claude Code gets the notes for
the start of a thread. Each run costs one short answer of the smallest Claude
model.

## What did not work

- The first version of the plugin read only the last message. Because of that, a
  real thread got no notes when it started. Our tests did not notice, because
  they sent only one message. The program `real_start.py` finds this problem.
- The plugin once ran a plain `git status`. That command locks the index of a
  clone for a moment. If the thread ran `git add` at that moment, `git add`
  could fail. The plugin now uses `git --no-optional-locks status`.
- A thread that printed a note file got the same note again from the plugin.
- The plugin kept its record of a thread only on the computer of the thread. If a
  thread paused for a long time, claude.ai gave it a new computer, and the thread
  got the same notes again. The plugin now also reads the list of notes in
  `pile/delivered`.
- The plugin asked Claude to report a missing title after such a pause, because
  the transcript no longer had the first messages. The plugin now asks for this
  report only in a new session.
- At first, a thread got at most 12 notes in all. By 19:30 UTC on December 28,
  2026, 26 threads had got 629 notes. Because of the limit, they had missed 384
  other notes. About half of the missed notes were about a step. Notes about an
  error message had taken many of the 12 places. We replayed the records with
  the two limits of today. In the replay, the same threads missed 91 notes.
  These numbers come from our private records. A reader cannot check them.
- At first, the reminder to start the next work came when Claude ended a turn.
  In the main chat of a project on claude.ai, the plugin ran at that moment, but
  Claude never got the text. The reminder now comes after an action of Claude.

## Other programs

Claude Code, [Cursor](https://cursor.com/), and [GitHub
Copilot](https://github.com/features/copilot) can show a rule when an agent
opens a file that you chose. The plugin
[hookify](https://github.com/anthropics/claude-plugins-official/tree/main/plugins/hookify)
can also show a rule for a command. If one of these programs shows a rule, the
rule stays until somebody deletes it. If a command prints an error, none of
these rules can react to the error. Claude Code can run a program of your own
after a command fails. For this reason, we wrote this plugin.
