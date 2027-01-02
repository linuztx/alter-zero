# Signing out with `/logout`

The account and key lists in `/login` both write to the same credential
file. A single searchable list in `/logout` lets someone who uses both
find a provider without remembering which list it came from. The rows
label the credential as an API key or OAuth. A local server can have a
token too. Its address alone never counts as a credential.

```
────────────────────────────────────────────────────────────────────────────────
  Sign out
  Remove a saved API key or OAuth sign-in for all directories

  ❯ Search by name or variable

  → ChatGPT Codex    OAuth               ChatGPT Codex
    GitHub Copilot   OAuth               Saved as CHATGPT_CODEX_REFRESH_TOKEN in
    OpenRouter       API key · in use    ~/.alter-zero/.env
    (1/3)

  ↑↓ navigate  enter select  esc close
────────────────────────────────────────────────────────────────────────────────
```

The page is `/login`'s list (`model_view::StatusListPage`,
`docs/llm/llm.md`). Each row names its providers, then, in a column of its
own, what the credential is: `API key`, `OAuth`, or `shell` when only the
shell supplies it. The credential the session's model runs on adds `in use`,
so the one row that changes the session stands out before Enter. Beside the
list, or under it on a narrow terminal, stands where the highlighted
credential is saved, in the words of `/login`'s key page (`saved_as`): a
variable's name on its own doesn't say what it is. A credential the shell
supplies too says that instead, since signing out can't end it. On a narrow
row the name gives way and the facts keep their seat.

The picker uses `KeyOnboarding`'s filter, window, paste and escape handling.
Enter opens the two-answer confirmation from `/archive`, with **Cancel**
selected. Going back preserves the filter and selection. The question names
the provider and the text names the variable and file. Only variable names
and provider metadata reach the page. A shell-only row explains how to
unset the variable. If both sources exist, removing the file copy leaves
the shell copy in effect. When the credential is in use and the shell
does not supply it, the question also says that the session switches to
the offline demo, the one consequence that reaches past the file. No
request is sent to revoke a key or account.

The boundary marks `in use` from the same providers the sign-out retires
(`ModelSession::signed_in_by`: every provider reading the variable, or for
the shared key the hosted ones without a key of their own). The row, the
warning and the switch therefore never disagree.

## What changes

- Read the provider table and credential file when opening the picker.
  Group providers sharing a variable. Treat ChatGPT Codex's legacy variable
  as part of its sign-in. Show the generic `ALTER_ZERO_API_KEY` once as a
  shared key, never as a separate account at every provider.
- Apply the removal to the current file under the same lock and private
  atomic replacement as `/login`. Remove every matching assignment, including
  duplicates and exported lines. Preserve other variables, blank lines and
  comments. Refuse a change to the selected credential since the picker
  opened. A late OAuth rotation must not recreate a removed sign-in: for
  the rest of the process `EnvFile::rotate` writes no first rotation to a
  name `EnvFile::remove` took out of that store, whatever its source (the
  shell, a legacy name, the shared key a sign-in began as), nor from a
  shell variable it took out. A sign-in saved later rotates as usual.
- Refresh key resolution and image generation, forget cached credentials,
  retire pending model lists and discard kept listings for affected providers.
  When the active model loses its credential, return to the offline demo
  and keep the conversation and saved model preference. The recorder
  follows, so a conversation started there is saved as the demo's. A provider named
  in `ALTER_ZERO_PROVIDER` still needs a credential unless it accepts
  keyless requests. A new sign-in and `/model` can switch back.
- Keep what a shell copy still in effect needs. A refresh token rotates,
  so the saved copy may be what the exported token turned into, and the
  session goes on presenting it. That chain is not forgotten
  (`llm::auth::forget_removed`): the shell's token would then present
  the retired original. Another account's saved copy is forgotten as
  usual. The chain's later rotations stay in memory: the removal above
  keeps them out of the file, where they would recreate the removed copy.
- Refuse `/logout` while a turn runs, and again at the confirmation if a
  follow-up started one, worded like `/resume` and `/fork`:
  `/logout is disabled while a task is in progress`. Unlike `/login`, it
  cannot leave the turn alone: signing out forgets the cached tokens minted
  from the credential, which the running turn may still need for its next
  request.

See `docs/llm/llm.md` for credential precedence, `docs/llm/model-cache.md`
for list invalidation and `docs/architecture/view-flow.md` for compact pages.

## Testing

- `src/llm/keystore.rs`: removing every spelling while unrelated lines
  stay byte for byte, refusing a busy store rather than writing without
  the lock, refusing a replaced sign-in or an unreadable store, and writing
  a first rotation only while its source still resolves, never to a
  removed name, even from the shared key, nor from a removed shell copy.
  Each rotating provider also checks that a late rotation cannot undo a
  sign-out, and that a sign-out keeps the chain an exported token still
  presents.
- `src/llm/meta.rs`: forgetting only the chosen provider's minted key,
  and keeping the one the shell still exports.
- `src/app/tests/login.rs`: the refusal mid-turn and at a confirmation a
  follow-up turn overtook, filtering and the Cancel default, Esc and Ctrl+C
  never removing anything, shell-only rows, shared variables and the
  shared key.
- `src/ui/tests/login_view.rs`: shedding to the search line at every
  height, a confirmation that shows no value, hints that keep `esc close`
  and `esc back` on a narrow terminal, where the highlighted credential is
  saved, and the `in use` mark with the offline-demo warning, left out when
  the shell supplies the credential.
- `scripts/smoke/phases/202-logout.sh`: the whole flow against a stub
  provider, from the legacy ChatGPT spelling and a stale confirmation to
  the switch to the offline demo, the rollout a demo conversation then
  writes, `/model` afterwards, and shell copies.
