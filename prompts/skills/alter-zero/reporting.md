# Reporting a bug or requesting a feature

Issues are public: https://github.com/linuztx/alter-zero/issues. A vulnerability is never reported here: `SKILL.md` says where it goes.

## Report a bug

1. **Check that it is Alter Zero's, and still there.** A wrong answer is the model's, a refusal, a rate limit or an outage is usually the provider's, and a failing build is the project's. Look an error up in `docs/guides/troubleshooting.md`. If `CHANGELOG.md` lists a fix in a newer release, the answer is to update.
2. **Look for an existing issue** with `gh issue list --repo linuztx/alter-zero --state all --search "<words>"`, or without `gh`, joining the words with `+`:

   ```bash
   curl -fsSL "https://api.github.com/search/issues?per_page=10&q=repo:linuztx/alter-zero+is:issue+<words>" |
     python3 -I -c 'import json, sys; r = json.load(sys.stdin); print(r["total_count"], "found"); [print(i["state"], i["html_url"], i["title"]) for i in r["items"]]'
   ```

   If there is one, send the user to it: a comment there helps more than a duplicate.
3. **Collect the facts by running commands:** the version and how it was installed; the OS (`uname -srm`, with `sw_vers -productVersion` on macOS, `/etc/os-release` on Linux, or `Get-CimInstance Win32_OperatingSystem` in PowerShell); the terminal (`$TERM_PROGRAM`, `$TERM`), and any tmux, screen, herdr or SSH in between.
4. **Ask for what only the user saw:** the steps, whether it happens every time and since which version, what they expected, what happened, the exact error, and the provider, model and permission mode in the footer. A screenshot or `tmux capture-pane -p` shows a display bug best, and `--verbose` logs an `alter-zero -p` run. Say so if the offline demo has it too (`ALTER_ZERO_DUMMY=1 alter-zero`).
5. **Draft it:** a title saying what goes wrong, then *What happened*, *Steps to reproduce*, *What I expected*, *Environment* and *Error output or screenshot*.
6. **Take out what must not be public:** keys, tokens, passwords, `Authorization` headers, `<secret:…>` values, anything from `.env`, and private code, paths and names the user hasn't cleared.
7. **Show the user the exact title and body, and let them file it.** An issue is public and under their name, so give them a link that opens GitHub's form filled in. Save the text as `title.txt` and `body.md` in a temporary directory and run this there:

   ```bash
   python3 -I - title.txt body.md <<'EOF'
   import sys, urllib.parse as u
   title, body = (open(p, encoding="utf-8").read().strip() for p in sys.argv[1:])
   print("https://github.com/linuztx/alter-zero/issues/new?title=" + u.quote(title, safe="") + "&body=" + u.quote(body, safe=""))
   EOF
   ```

   In PowerShell, `[uri]::EscapeDataString($text)` encodes each value. GitHub refuses a link over about 8,000 characters, so long output goes in a comment afterwards. File it yourself only when the user asks you to and has read the final text, with `gh issue create --repo linuztx/alter-zero --title "<title>" --body-file body.md`. In a headless run (`-p`), print the draft and the link instead of filing it.

## Request a feature

Search, draft, show and file it the same way. Start with the problem: what the user was trying to do and what got in the way. Then the change they want, and how Claude Code or Codex does it, if they do. An idea can be talked through on the Discord first, and someone with the change ready can open a pull request without an issue.
