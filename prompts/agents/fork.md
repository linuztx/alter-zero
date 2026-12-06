---
name: fork
description: A copy of you that inherits this whole conversation and runs on your model and tools, so a short prompt is enough. Use it for a side task that leans on what this chat already knows, keeping that task's tool output out of your context.
# `context: fork` — an agent of this type starts from a copy of the
#   conversation that launches it: the launcher's system prompt, its tools
#   and every message so far, then a note saying it is a fork, then its task.
#   Drop the key and the type starts fresh, like general-purpose.
#
# `model:` — ignored here: a fork always runs on the session's own model,
#   the one that has already read the conversation it copies (its prompt
#   cache is what makes the copy cheap).
#
# `tools:` — omit it for every tool, which is what this file does. A list
#   limits what the fork may RUN; it is still offered the launcher's whole
#   set, so its requests share the launcher's cached prefix. The Agent tool
#   never runs, nor do AskUserQuestion and the task list: a fork cannot
#   nest, ask the user, or tick off the launcher's tasks.
#
# Anything written BELOW the closing `---` is read by agents of this type
# after the note every fork reads, ahead of their task — a standing
# instruction for the type. There is nothing below it here.
context: fork
---
