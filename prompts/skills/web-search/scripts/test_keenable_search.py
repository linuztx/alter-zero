"""Tests for keenable_search.py — Keenable's own request shape and the
session notice it strips. The shared MCP decoding is tested in
test_mcp_http.py. No network.

    python3 -m unittest discover -s prompts/skills/web-search/scripts -p 'test_*.py'
"""

import os
import sys
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from keenable_search import (  # noqa: E402
    fetch_arguments,
    main,
    mcp_headers,
    search_arguments,
    without_session_notice,
)

# The notice Keenable puts ahead of every tool result, live and verbatim.
NOTICE = (
    "session_id: ks_B6VzVDSM34dDX6a8jrbFHM (send this as session_id on your"
    " next Keenable search or fetch call)"
)


class Request(unittest.TestCase):
    def test_keyless_names_the_app_and_sends_no_key(self):
        self.assertEqual(mcp_headers(None), {"X-Keenable-Title": "alter-zero"})

    def test_a_key_rides_in_its_own_header(self):
        # Keenable reads a key from X-API-Key; a bearer token there is an
        # OAuth sign-in, and a key sent that way is refused.
        self.assertEqual(mcp_headers("k")["X-API-Key"], "k")
        self.assertNotIn("Authorization", mcp_headers("k"))

    def test_a_search_sends_the_query_count_and_session(self):
        self.assertEqual(
            search_arguments("ratatui inline viewport", 5, "s"),
            {"query": "ratatui inline viewport", "max_results": 5, "session_id": "s"},
        )

    def test_filters_ride_only_when_given(self):
        args = search_arguments(
            "q", 3, "s", objective="why", site="ratatui.rs", after="7d", mode="realtime"
        )
        self.assertEqual(args["objective"], "why")
        self.assertEqual(args["site"], "ratatui.rs")
        self.assertEqual(args["published_after"], "7d")
        self.assertEqual(args["mode"], "realtime")

    def test_a_fetch_sends_its_urls_and_steering_only_when_given(self):
        self.assertEqual(
            fetch_arguments(["https://a"], "s"), {"urls": ["https://a"], "session_id": "s"}
        )
        args = fetch_arguments(["https://a"], "s", prompt="the LTS version", max_chars=3000)
        self.assertEqual(args["prompt"], "the LTS version")
        self.assertEqual(args["max_chars"], 3000)


class Render(unittest.TestCase):
    def test_the_session_notice_is_dropped_and_the_results_kept(self):
        text = f"{NOTICE}\n\nTitle: A\nURL: https://a\nSnippets:\none"
        self.assertEqual(without_session_notice(text), "Title: A\nURL: https://a\nSnippets:\none")

    def test_a_notice_after_the_results_is_dropped_too(self):
        # An error result carries it as its last content part.
        self.assertEqual(without_session_notice(f"Error: bad\n{NOTICE}"), "Error: bad")

    def test_text_without_a_notice_passes_through(self):
        self.assertEqual(without_session_notice("Title: A"), "Title: A")

    def test_every_result_reaches_the_agent_uncut(self):
        body = "\n\n---\n\n".join(f"Title: R{i}\nSnippets:\n" + "x " * 5000 for i in range(10))
        self.assertEqual(without_session_notice(f"{NOTICE}\n\n{body}"), body)


class Options(unittest.TestCase):
    def sent(self, argv, env=None):
        """The (payload, headers, render) `main` hands to the request."""
        with (
            mock.patch.dict(os.environ, env or {}, clear=False),
            mock.patch("keenable_search.run", return_value=0) as run,
        ):
            for name in ("KEENABLE_API_KEY", "KEENABLE_SESSION_ID"):
                if name not in (env or {}):
                    os.environ.pop(name, None)
            self.assertEqual(main(argv), 0)
        _, payload, headers, render = run.call_args.args
        return payload, headers, render

    def test_a_search_calls_search_web_pages(self):
        payload, _, render = self.sent(["-n", "3", "--site", "docs.rs", "rust", "viewport"])
        params = payload["params"]
        self.assertEqual(params["name"], "search_web_pages")
        self.assertEqual(params["arguments"]["query"], "rust viewport")
        self.assertEqual(params["arguments"]["max_results"], 3)
        self.assertEqual(params["arguments"]["site"], "docs.rs")
        self.assertEqual(render(f"{NOTICE}\n\nTitle: A"), "Title: A")

    def test_a_fetch_calls_fetch_page_content(self):
        payload, _, _ = self.sent(["--fetch", "https://a", "https://b", "--prompt", "p"])
        params = payload["params"]
        self.assertEqual(params["name"], "fetch_page_content")
        self.assertEqual(params["arguments"]["urls"], ["https://a", "https://b"])
        self.assertEqual(params["arguments"]["prompt"], "p")

    def test_list_asks_for_the_tools(self):
        payload, _, _ = self.sent(["--list"])
        self.assertEqual(payload["method"], "tools/list")

    def test_the_session_id_is_kept_from_the_environment(self):
        payload, _, _ = self.sent(["q"], {"KEENABLE_SESSION_ID": "mine"})
        self.assertEqual(payload["params"]["arguments"]["session_id"], "mine")

    def test_without_one_each_run_mints_its_own(self):
        first = self.sent(["q"])[0]["params"]["arguments"]["session_id"]
        second = self.sent(["q"])[0]["params"]["arguments"]["session_id"]
        self.assertRegex(first, r"^[0-9a-f]{32}$")
        self.assertNotEqual(first, second)

    def test_the_key_is_read_from_the_environment(self):
        _, headers, _ = self.sent(["q"], {"KEENABLE_API_KEY": "secret"})
        self.assertEqual(headers["X-API-Key"], "secret")

    def test_json_asks_for_the_raw_document(self):
        payload, _, _ = self.sent(["--json", "q"])
        self.assertEqual(payload["params"]["arguments"]["output_format"], "json")


if __name__ == "__main__":
    unittest.main()
