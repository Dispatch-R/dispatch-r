# Handoffs: how a new session takes over work

Other names for this: handoff note, session handover, context transfer, agent
memory, progress file.

The longer a session with an LLM agent gets, the more each step
[costs](costs.md). The agent also loses details of the early messages. For these
reasons, we start a new session for each new task. The old session first writes
a handoff note of at most one page. The note lists the finished work, the next
step, and the decisions of the project's owner. The new session reads the note
and goes on with the work.

Each piece of work has one note, and every session changes that note.

## Write the note

You can write the note by hand or with any LLM tool. Keep the notes outside the
repository. Every session needs to be able to read them.

1. Copy the parts from the table below, or print an empty note with `handoff.py
   form`.
2. Fill in every part. If a part has nothing, write "none yet". An empty part
   looks as if you forgot it.
3. Check the note with `handoff.py check`, or go through the table yourself.
4. Before the session stops, save a copy of the note. Then bring the note up to
   date.

| Part | Contents |
|---|---|
| Goal | One or two sentences about the purpose of the work. |
| Done | A link or a path for each finished piece. |
| Next | One step, after the word "Step:". A second line starts with "Finished when:" and describes how to see that the step is done. |
| Saved, not finished | Work that nobody has merged yet, where it is, and what is left. |
| Decided | What the owner decided, and why. Each decision quotes the owner and gives the date and the time of the message, such as (Alex 2026-12-05 10:15). |
| Tried and failed | What did not work, and why. |
| Waits for the owner | The open question, and when you asked it. |
| Read first | At most five files. |
| Old session | A link to the old session. A line that starts with "Search words:" has three words or phrases that help to search it, with commas between them. |

If an agent had the idea and the owner only agreed to it, say so in the note.
Otherwise, the next session could think that the idea came from the owner.

## Take over the work

1. Read the note and the files under "Read first".
2. Write down what you will do, what the owner already decided, and what you
   must not do. The person or the agent who started you can then see a
   misunderstanding before you change anything.
3. Before you ask the owner a question, look for the answer in the old session
   and in the owner's messages.

If you use our [plugin](plugin/README.md#a-new-thread-gets-its-handoff-note), a
new thread gets the note when it starts.

## Keep the owner's exact words

We save every message from the owner in one file. Each message has its date and
time. For an example, see [The file of the owner's
messages](plugin/README.md#the-file-of-the-owners-messages). Before an agent
decides something, it searches this file for the topic. If two messages
disagree, the newer one counts.

A summary can change the meaning of a message. If an agent writes that the owner
decided something, the agent has to quote the owner. The quotation has to be a
whole sentence, because a part of a sentence can have the opposite meaning.

## Programs

You can use `handoff.py` and `find_words.py` with any LLM tool or with none.
They need [Python](https://www.python.org/) 3.11 or later. Every command except
`form` also needs the [settings of the plugin](plugin/README.md#set-it-up). The
plugin itself does not have to run.

| Command | Result |
|---|---|
| `python3 agent-workflow/plugin/hooks/handoff.py check NOTE` | Lists the problems of a note: an empty part, a file that is not there, more than one page of text, or a decision without a correct quotation. |
| `python3 agent-workflow/plugin/hooks/handoff.py print NOTE` | Prints the note for the new session. Below the note, it prints the owner's messages that the note quotes. |
| `python3 agent-workflow/plugin/hooks/handoff.py archive NOTE` | Saves a copy of the note. |
| `python3 agent-workflow/plugin/hooks/find_words.py WORD` | Lists the owner's messages that have the word. With `--read`, it prints these messages in full. |

We still use earlier versions of these programs, because our own files have an
older format.

## What we learned

These numbers come from our private notes. A reader cannot check them.

- **A test of the notes:** On December 27, 2026, we wrote notes about two pieces
  of work. We also wrote five questions about each piece. A small model got only
  a note and had to answer the questions. For the first note, it answered four
  of five. It did not know whether a part of the work was finished, because the
  form had no place for unfinished work. We added the part "Saved, not finished"
  to the form, and we removed a contradiction from that note. The model then
  answered all five questions for both notes. The test was probably too easy,
  because the agent that wrote the notes also wrote the questions.
- **Decisions change when somebody retells them.** On December 31, 2026, an
  agent compared our notes with the owner's messages. It found 15 passages that
  did not match the messages. In 11 of these passages, the note had the opposite
  of the owner's decision. A few of the 11 had been right until the owner
  decided something new. Because of these wrong notes, `handoff.py` now checks
  that each decision quotes the owner.

## What did not work

- **Notes of any length.** On December 27, 2026, our shortest note had about 60
  words, and the longest had more than 9,000. Now a note has at most 500 words,
  and it names the files that have the details.
- **A new note for each session.** The next session had to find out which note
  was the right one. Now each piece of work has one note.
- **A search for parts of words.** On December 27, 2026, a search for "cat"
  found 43 messages. Only 10 of them had that word. The others had a word such
  as "category". The search now finds whole words. If other messages have the
  word only inside a longer word, `find_words.py` prints how many there are.

## Limits

- `handoff.py` can check that a quotation is correct. It cannot check that the
  note explains the quotation correctly.
- We do not know yet whether the notes save time or money. We have not compared
  sessions with a note and sessions without one. The page about costs has a
  [simulation of when to hand work over](costs.md#lower-the-cost-with-any-tool).

## Sources

- [Effective harnesses for long-running
  agents](https://www.anthropic.com/engineering/effective-harnesses-for-long-running-agents)
  describes a similar method. Each session writes a summary into a progress file
  and commits its work to [Git](https://git-scm.com/). The next session reads
  the file and the git history first.
