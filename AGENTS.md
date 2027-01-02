# Dispatch-R: notes for LLM coding agents

Dispatch-R is model railroad control and operations software in
[Rust](https://www.rust-lang.org/): a from-scratch reimagining of
[JMRI](https://www.jmri.org/) with a railroader-first interface.

Every rule of the project applies to you exactly as it applies to a person. This
page has the rules that you need all the time. The table at the end lists what
to read before each type of work. If you have not read a rule, it still applies
to you.

If you were started as a reviewer, follow the brief you were given. Of this page,
you need only the section "Rules that always apply".

## Rules that always apply

- **Safety.** Never send a command to a real layout, and never write to a layout
  folder that someone uses. Never edit a file listed in
  `docs/process/protected-files.txt` unless your task names the file.
- **Never lose work.** Before you delete, overwrite, or move anything, make sure
  that it is committed or backed up. If a script offers `--dry-run`, use that
  first.
- **Your own clone.** Work in a clone of your own. Never touch the copy that
  belongs to the person who started you.
- **Review comes first.** A new reviewer reads every change before you commit
  it. A new reviewer reads every plan before you show it to the person who
  started you. On [an MVP branch](docs/process/llm-agents.md#mvp-branches), you can
  commit before the review.
- **A person follows the work.** Never commit work that no person has read,
  corrected, or steered.
- **A person merges your work.** Your work reaches the main branch only through
  a pull request. Never push to the main branch on
  [GitHub](https://github.com/), and never force a push. Never merge a pull
  request. If you work for the project's owner, [Pull
  requests](docs/process/llm-agents.md#pull-requests) describes the one
  exception, which is for updates from
  [Dependabot](https://docs.github.com/code-security/dependabot).
- **Never copy or translate the code of JMRI,** [DCC-EX](https://dcc-ex.com/),
  or any other program with an incompatible license. A license is incompatible if
  it does not let us use the program's code in Dispatch-R. If you have opened the
  source of such a program for one part of the work, do not write the code for
  that part.
- **Do not write `unsafe` code.** If only `unsafe` code would work, stop and ask
  the project's owner.
- **Never weaken a test or a check to get past it.** Fix the problem that it
  found. If a check refuses good work, follow the steps for a false report in
  [CODE_QUALITY.md](CODE_QUALITY.md).
- **Keep private things out of the repository.** Whatever you commit must make
  sense to someone who has only the repository. Leave out personal details,
  plans, and private notes.
- **The owner sets the goals.** Only the project's owner can change the
  requirements or the vision, let someone break a rule, reverse a decision
  record, or settle a license question. If the person asks for something that
  goes against a requirement, the vision, a rule, or a decision record, tell
  them. If the work is meant for the project, wait for the owner's answer before
  you build it.
- **Write for people.** Everything that you make has to be accessible. A person
  must be able to carry on from your commits without an agent. Until they can,
  your work is not finished.
- **Write as you would talk,** most of all in code. Before you commit a new
  sentence or name, think how you would say it to someone who cannot see the
  code. If they would ask "which one?" or "of what?", put the answer in the
  sentence or the name. Friendly words are better than exact ones. For example,
  write `The first backup usually starts after a few seconds` instead of `The
  copier normally waits a few seconds before its first copy`.
- **Talk to the person in plain words.** Recommend one clear option instead of
  listing several.

## Find out who you work for

Look for a file named `AGENTS.local.md` or `CLAUDE.local.md`. In that file, find
out whether the person who started you is the project's owner. The file also
names other private notes. Read the parts that cover your work. None of these
files is ever committed. If there is no such file, ask. Until you know, treat
the person as someone who is not the owner. Then read [how to work for the
owner, and for anyone
else](docs/process/llm-agents.md#the-project-and-the-person-you-are-working-for).

## What to read, and when

| Before you do this | Read this |
|---|---|
| Plan, design, or recommend something, or change what Dispatch-R does | The [guiding principles](docs/VISION.md#guiding-principles), the parts of the [requirements](docs/REQUIREMENTS.md) about your subject, the [decision records](docs/architecture/README.md) about your subject, and [how to search for passages](docs/process/llm-agents.md#passages-about-the-subject-of-your-work) |
| Change code, a test, a script, or a dependency | [CODE_QUALITY.md](CODE_QUALITY.md), [Wording](docs/process/llm-agents.md#wording), the [rules](CONTRIBUTING.md#the-rules), the [steps for every change](CONTRIBUTING.md#steps-for-every-change), and the [requirements](docs/REQUIREMENTS.md) and [decision records](docs/architecture/README.md) about your subject |
| Change a document, or a rule of the project | [CODE_QUALITY.md](CODE_QUALITY.md), [Wording](docs/process/llm-agents.md#wording), [the rules](CONTRIBUTING.md#the-rules) in CONTRIBUTING.md, the [accessibility checklist](docs/process/accessibility-checklist.md), and [how to search for passages](docs/process/llm-agents.md#passages-about-the-subject-of-your-work) |
| Change a screen or a mockup | The [accessibility checklist](docs/process/accessibility-checklist.md), step 1 of the [steps for every change](CONTRIBUTING.md#steps-for-every-change), and the record on [translation](docs/architecture/0002-translation.md) |
| Match something that JMRI or another program does | [JMRI: match it, never copy it](CONTRIBUTING.md#jmri-match-it-never-copy-it) and [Matching JMRI](docs/process/llm-agents.md#matching-jmri) |
| Change a protected file | [Protected code](CONTRIBUTING.md#protected-code) and the [steps for agents](docs/process/llm-agents.md#protected-code) |
| Set up a clone | [Your own folder](docs/process/llm-agents.md#your-own-folder) |
| Ask for a review, or commit | The [steps for every change](CONTRIBUTING.md#steps-for-every-change), [Review](docs/process/llm-agents.md#review), and [Committing](docs/process/llm-agents.md#committing). From the page on how work is reviewed, read only two sections. Read [If you did the work](docs/process/review.md#if-you-did-the-work). Read [The comment read](docs/process/review.md#the-comment-read) down to the line "Copy from here down". If findings are still open after the third review, also read the paragraph "After the last round" in [the brief](docs/process/review.md#the-brief). If you change the review gate or its hooks, also read the paragraph in that brief that begins "When the work changes the gate". |
| Work on a branch whose name starts with `mvp/` | [Try out a new workflow](CONTRIBUTING.md#try-out-a-new-workflow) and [MVP branches](docs/process/llm-agents.md#mvp-branches) |
| Push, or open a pull request | [Pull requests](docs/process/llm-agents.md#pull-requests) and the [checks](docs/process/checks.md) |
| Ask the owner to approve a text | [Asking the owner to approve a text](docs/process/llm-agents.md#asking-the-owner-to-approve-a-text) |
| Push to [Tangled](https://tangled.org/) while GitHub is down | [The mirror](docs/process/llm-agents.md#the-mirror) |
| Record a new direction from the owner | [When the project's direction changes](docs/process/llm-agents.md#when-the-projects-direction-changes) |
| Write about LLMs | [AI_POLICY.md](AI_POLICY.md) |
| Copy our methods to another project, or change a method that `agent-workflow/` describes | [agent-workflow/](agent-workflow/README.md) |
