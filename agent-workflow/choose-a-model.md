# Choose a model and an effort level

Other names for this: model routing, model selection, reasoning effort, thinking
budget, escalation.

Take the model and the effort level from a table before the work starts. If the
checks can judge new code, start with low effort. If only a person can judge the
work, such as a design, start with high effort. If the checks refuse the work
twice, start a new session with a stronger model or more effort.

The effort level is a setting of the model. With high effort, the model writes
more hidden text before it answers. Each answer then takes longer and costs
more. Some tools have no such setting.

## Choose before the work starts

1. Decide which row of the table fits the task. Take the model and the effort
   from that row. Then nobody chooses the biggest model out of habit.
2. Write down the choice. Later, you can compare the cost and the result of each
   choice.
3. Start a new session for the task.

| Work | Model | Effort |
|---|---|---|
| Open or watch a pull request, or update a dependency | middle | medium |
| Look something up and write a report | middle | medium |
| Write code or tests that the checks can judge | strong | low |
| Plan, design a screen, choose wording, or change something that touches safety, permissions, or saved data | strong | high |

On December 27, 2026, our middle model was Claude Sonnet 5.6. Our strong model
was Claude Opus 5.6. If you use models from another company, keep the rows and
fill in the names of your models.

## Change to a stronger model

Change at once if one of these things happens:

- The checks refused the work twice.
- The agent is guessing, or it cannot explain why its answer is right.
- A repair failed, and the agent cannot explain why.
- A reviewer finds the same type of mistake again.
- The work touches safety or permissions, and the agent does not fully follow
  the code.

Switch to the stronger model before you try again. Have the old session save its
notes. Then start a new session with the stronger model.

A reviewer can also ask for a stronger model. The agent that did the work must
not turn the request down.

## What we know so far

- **The table is a guess.** We filled in the table after we looked at prices and
  published tests. We have not compared the models on our own tasks yet. When we
  compare them, we will add the result to the [list of trials](trials.md).
- **A study supports starting with low effort.** In [the
  study](https://arxiv.org/abs/2610.34491), an agent started each task at the
  lowest effort. If the result was wrong, the agent tried again at the highest
  effort. The authors also ran every task at the highest effort. For the median
  model, starting low cost 25.3% less on math problems, 41.5% less on science
  questions, and 15.5% less on coding tasks.
- **A model is bad at choosing its own effort level.** In the same study, the
  effort that a model chose for itself worked no better than a random effort.
  For this reason, we take the effort from a table.

## What did not work

At first, nobody chose a model for each task. Most sessions used the strongest
one. Easy work then used the strongest model too.

## Limits

- The method needs checks that catch mistakes. If your checks are weak, bad work
  gets past them. The study above also needed a reliable way to tell that a
  result was wrong.
- The names of the models change every few months. Look at the table again when
  a new model comes out.
