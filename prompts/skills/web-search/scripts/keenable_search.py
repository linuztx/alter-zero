#!/usr/bin/env python3
"""Keyless web search and Markdown page reads through Keenable's hosted MCP.

Keenable accepts stateless tools/list and tools/call POSTs at /mcp without
an API key or an initialize handshake. The session_id in its results is a
tool argument for follow-up calls, not an MCP transport session.

What it shows (checked against the live service, 2026-12):

- Every result opens with `session_id: … (send this as session_id on your
  next …)`. Keenable accepts an id the client chose, so KEENABLE_SESSION_ID
  keeps one for the conversation, a run mints its own without it, and the
  notice is dropped from what is printed: the script sends the id itself.
- A key rides in X-API-Key (KEENABLE_API_KEY); a bearer token there is read
  as an OAuth sign-in. A keyless client names itself in X-Keenable-Title.
- Past the keyless hourly limit a tool call is an isError result, HTTP 200
  and no header, with `Retry after: Ns` in its text; mcp_http.py reads it as
  a rate limit.

Tests: test_keenable_search.py beside it in the repository (not seeded).
"""

import argparse
import os
import re
import sys
import uuid

# Find the sibling helper even with -I, without writing a __pycache__ next to it.
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from mcp_http import run, tool_call_body, tools_list_body  # noqa: E402

MCP_ENDPOINT = "https://api.keenable.ai/mcp"
# Keenable asks a keyless client to name itself.
APP_TITLE = "alter-zero"
# The session notice, a line of its own wherever it falls in the text.
SESSION_NOTICE = re.compile(r"^session_id: \S+ \(send this as session_id[^\n]*\)\n*", re.MULTILINE)


def mcp_headers(key):
    """The app's name, and the key in Keenable's own header when there is one."""
    headers = {"X-Keenable-Title": APP_TITLE}
    if key:
        headers["X-API-Key"] = key
    return headers


def without_session_notice(text):
    """The tool text without Keenable's session notice, which asks for a step
    the script already takes."""
    return SESSION_NOTICE.sub("", text).strip("\n")


def main(argv=None):
    parser = argparse.ArgumentParser(description="Keenable search and page fetch, keyless, over MCP.")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--fetch", action="store_true", help="read the URLs given as Markdown")
    mode.add_argument("--list", action="store_true", help="list Keenable's MCP tools")
    parser.add_argument("words", nargs="*", help="a search query, or URLs with --fetch")
    parser.add_argument("-n", type=int, metavar="N", help="search result count (1–50, default 5)")
    parser.add_argument("--objective", help="for search: what a useful source should say")
    parser.add_argument("--site", metavar="HOST", help="for search: only results from this site")
    parser.add_argument("--after", metavar="WHEN", help="for search: only pages published after 7d, 1mo, 2026-01-01")
    parser.add_argument("--mode", choices=["pro", "realtime"], help="for search: pro (default) or realtime")
    parser.add_argument("--prompt", help="for --fetch: what to extract from each page")
    parser.add_argument("--max-chars", type=int, help="for --fetch: character limit per page")
    parser.add_argument("--json", action="store_true", help="print the raw JSON result")
    args = parser.parse_args(argv)
    search_only = (args.n, args.objective, args.site, args.after, args.mode)

    if args.fetch:
        if not 1 <= len(args.words) <= 10:
            parser.error("--fetch requires 1 to 10 URLs")
        if any(v is not None for v in search_only):
            parser.error("-n, --objective, --site, --after and --mode are only for search")
        if args.max_chars is not None and args.max_chars < 1:
            parser.error("--max-chars must be positive")
        arguments = {"urls": args.words}
        if args.prompt is not None:
            arguments["prompt"] = args.prompt
        if args.max_chars is not None:
            arguments["max_chars"] = args.max_chars
        tool = "fetch_page_content"
    elif args.list:
        if args.words or args.json or any(
            v is not None for v in (*search_only, args.prompt, args.max_chars)
        ):
            parser.error("--list takes no search or fetch arguments")
        return run(MCP_ENDPOINT, tools_list_body(), mcp_headers(None))
    else:
        query = " ".join(args.words).strip()
        if not query:
            parser.error("a search query is required")
        if args.prompt is not None or args.max_chars is not None:
            parser.error("--prompt and --max-chars require --fetch")
        count = args.n if args.n is not None else 5
        if not 1 <= count <= 50:
            parser.error("-n must be between 1 and 50")
        arguments = {"query": query, "max_results": count}
        filters = {
            "objective": args.objective,
            "site": args.site,
            "published_after": args.after,
            "mode": args.mode,
        }
        arguments.update({k: v for k, v in filters.items() if v is not None})
        tool = "search_web_pages"

    arguments["session_id"] = os.environ.get("KEENABLE_SESSION_ID") or uuid.uuid4().hex
    if args.json:
        arguments["output_format"] = "json"
    key = os.environ.get("KEENABLE_API_KEY") or None
    return run(MCP_ENDPOINT, tool_call_body(1, tool, arguments), mcp_headers(key), without_session_notice)


if __name__ == "__main__":
    sys.exit(main())
