#!/usr/bin/env python3
"""Keyless web search and Markdown page reads through Keenable's hosted MCP.

Keenable accepts stateless tools/list and tools/call POSTs at /mcp without
an API key or an initialize handshake. The session_id in its results is a
tool argument for follow-up calls, not an MCP transport session.
"""

import argparse
import os
import sys

# Find the sibling helper even with -I, without writing a __pycache__ next to it.
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from mcp_http import run, tool_call_body, tools_list_body  # noqa: E402

MCP_ENDPOINT = "https://api.keenable.ai/mcp"


def main(argv=None):
    parser = argparse.ArgumentParser(description="Keenable search and page fetch, keyless, over MCP.")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--fetch", action="store_true", help="read the URLs given as Markdown")
    mode.add_argument("--list", action="store_true", help="list Keenable's MCP tools")
    parser.add_argument("words", nargs="*", help="a search query, or URLs with --fetch")
    parser.add_argument("-n", type=int, metavar="N", help="search result count (1–50, default 5)")
    parser.add_argument("--objective", help="for search: what a useful source should say")
    parser.add_argument("--prompt", help="for --fetch: what to extract from each page")
    parser.add_argument("--max-chars", type=int, help="for --fetch: character limit per page")
    parser.add_argument("--session-id", help="the session_id returned by the previous Keenable call")
    args = parser.parse_args(argv)

    if args.fetch:
        if not 1 <= len(args.words) <= 10:
            parser.error("--fetch requires 1 to 10 URLs")
        if args.n is not None or args.objective is not None:
            parser.error("-n and --objective are only for search")
        if args.max_chars is not None and args.max_chars < 1:
            parser.error("--max-chars must be positive")
        arguments = {"urls": args.words}
        if args.prompt is not None:
            arguments["prompt"] = args.prompt
        if args.max_chars is not None:
            arguments["max_chars"] = args.max_chars
        tool = "fetch_page_content"
    elif args.list:
        if args.words or any(
            v is not None for v in (args.n, args.objective, args.prompt, args.max_chars, args.session_id)
        ):
            parser.error("--list takes no search or fetch arguments")
        return run(MCP_ENDPOINT, tools_list_body(), {})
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
        if args.objective is not None:
            arguments["objective"] = args.objective
        tool = "search_web_pages"

    if args.session_id:
        arguments["session_id"] = args.session_id
    return run(MCP_ENDPOINT, tool_call_body(1, tool, arguments), {})


if __name__ == "__main__":
    sys.exit(main())
