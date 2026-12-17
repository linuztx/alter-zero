#!/usr/bin/env python3
"""Keenable web search with no API key, over Keenable's hosted MCP server
(`https://api.keenable.ai/mcp`): one of the web-search skill's scripts.

    python3 keenable_search.py --list                     # Keenable's tools
    python3 keenable_search.py "ratatui inline viewport example"
    python3 keenable_search.py -n 3 --site docs.rs --after 1y "ratatui Viewport"
    python3 keenable_search.py --fetch https://nodejs.org/en/about/previous-releases --prompt "the current LTS"
    python3 keenable_search.py --json "..."               # the raw JSON text
    KEENABLE_API_KEY=... python3 keenable_search.py "..."

Standard library only; the MCP plumbing is `mcp_http.py`, which has to stay
in this directory. Tests: `test_keenable_search.py` beside it in the
repository (not seeded with the skill).

What it shows (checked against the live service, 2026-12):

- `/mcp` answers a bare, stateless JSON-RPC POST keyless (the public tier),
  as plain JSON. A key rides in `X-API-Key`; a bearer token there is an
  OAuth sign-in, and a bad one is a 401 error document, not JSON-RPC.
- The tools are `search_web_pages` (`query` required; `objective`, `site`,
  `published_after`, `mode`, `max_results` and more optional) and
  `fetch_page_content` (`urls`, at most 10 keyless; `prompt` extracts one
  detail, `max_chars` caps each page).
- Every result opens with `session_id: … (send this as session_id on your
  next …)`. Keenable groups a conversation's calls by it and accepts an id
  the client chose, so `KEENABLE_SESSION_ID` keeps one across runs, a run
  mints its own without it, and the notice is dropped from what is printed.
- Keyless calls share an hourly limit per address. Past it a tool call is an
  `isError` result, HTTP 200 and no header, with `Retry after: Ns` in its
  text, which `mcp_http.py` reads as a rate limit.
"""

import argparse
import os
import re
import sys
import uuid

# mcp_http.py sits beside this script. Python puts the script's directory on
# the import path by itself, but not in isolated mode (-I) or under
# PYTHONSAFEPATH, so put it there explicitly; and importing it must not leave
# a __pycache__ folder in the skill's directory.
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from mcp_http import run, tool_call_body, tools_list_body  # noqa: E402

MCP_ENDPOINT = "https://api.keenable.ai/mcp"
# Keenable asks a keyless client to name itself.
APP_TITLE = "alter-zero"
# The session notice, a line of its own wherever it falls in the text.
SESSION_NOTICE = re.compile(r"^session_id: \S+ \(send this as session_id[^\n]*\)\n*", re.MULTILINE)


def mcp_headers(key):
    """The request headers past the shared ones: the app's name, and the
    key, when there is one, in Keenable's own header."""
    headers = {"X-Keenable-Title": APP_TITLE}
    if key:
        headers["X-API-Key"] = key
    return headers


def search_arguments(query, max_results, session_id, objective=None, site=None, after=None, mode=None):
    """`search_web_pages`' arguments; each filter rides only when given."""
    arguments = {"query": query, "max_results": max_results, "session_id": session_id}
    optional = {"objective": objective, "site": site, "published_after": after, "mode": mode}
    arguments.update({k: v for k, v in optional.items() if v})
    return arguments


def fetch_arguments(urls, session_id, prompt=None, max_chars=None):
    """`fetch_page_content`'s arguments; the prompt and the cap ride only
    when given."""
    arguments = {"urls": list(urls), "session_id": session_id}
    if prompt:
        arguments["prompt"] = prompt
    if max_chars:
        arguments["max_chars"] = max_chars
    return arguments


def without_session_notice(text):
    """The tool text with Keenable's session notice dropped: the script sends
    the session id itself, so the notice would only ask the agent for a step
    it cannot take."""
    return SESSION_NOTICE.sub("", text).strip("\n")


def main(argv=None):
    parser = argparse.ArgumentParser(description="Keenable search, keyless, over MCP.")
    parser.add_argument("words", nargs="*", help="the query, or URLs with --fetch")
    parser.add_argument("-n", type=int, default=5, help="number of results (default 5)")
    parser.add_argument("--objective", help="what a useful page would state, in a sentence or two")
    parser.add_argument("--site", help="only results from this site, e.g. docs.rs")
    parser.add_argument("--after", help="only pages published after: 7d, 1mo, 2026-01-01")
    parser.add_argument("--mode", choices=["pro", "realtime"], help="pro (default) or realtime")
    parser.add_argument("--fetch", action="store_true", help="read the URLs given")
    parser.add_argument("--prompt", help="with --fetch: return only what this asks for")
    parser.add_argument("--max-chars", type=int, help="with --fetch: characters per page")
    parser.add_argument("--list", action="store_true", help="list Keenable's MCP tools")
    parser.add_argument("--json", action="store_true", help="print the raw JSON text")
    args = parser.parse_args(argv)
    if not args.list and not args.words:
        parser.error("a query (or URLs with --fetch) is required")
    key = os.environ.get("KEENABLE_API_KEY") or None

    session_id = os.environ.get("KEENABLE_SESSION_ID") or uuid.uuid4().hex
    if args.list:
        payload = tools_list_body()
    else:
        if args.fetch:
            tool = "fetch_page_content"
            arguments = fetch_arguments(args.words, session_id, args.prompt, args.max_chars)
        else:
            tool = "search_web_pages"
            arguments = search_arguments(
                " ".join(args.words),
                args.n,
                session_id,
                args.objective,
                args.site,
                args.after,
                args.mode,
            )
        if args.json:
            arguments["output_format"] = "json"
        payload = tool_call_body(1, tool, arguments)
    return run(MCP_ENDPOINT, payload, mcp_headers(key), without_session_notice)


if __name__ == "__main__":
    sys.exit(main())
