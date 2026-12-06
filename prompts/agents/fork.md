---
name: fork
description: A copy of you that starts with this whole conversation and carries out one directive on its own, returning a concise report. Use it for side work that needs what you already know; give it a short directive, not a full briefing.
# `context: fork` — an agent of this type starts from a copy of the
#   conversation that launches it: the launcher's system prompt, its tools and
#   every message so far, then a note saying it is a fork, then its directive.
#   Any type may say it. Drop the key and this one starts fresh, like
#   general-purpose (see general-purpose.md for every other key).
#
# `model:` — ignored here: a fork always runs on the session's own model, the
#   one that has already read the conversation it copies (its prompt cache is
#   what makes the copy cheap).
#
# `tools:` — omit it for every tool, which is what this file does. A list
#   limits what the fork may RUN; it is still offered the launcher's whole set,
#   so its requests share the launcher's cached prefix. Agent and its
#   companions never run, nor do AskUserQuestion and the task tools: a fork
#   cannot nest, ask the user, or change the launcher's task list.
#
# Anything written BELOW the closing `---` is read by agents of this type after
# the note every fork reads, ahead of their directive: a standing instruction
# for the type. There is nothing below it here.
context: fork
---
