"""Offline tests for the web-search skill's Keenable MCP client.

    python3 -m unittest discover -s prompts/skills/web-search/scripts -p 'test_*.py'
"""

import io
import json
import os
import sys
import unittest
from contextlib import redirect_stderr, redirect_stdout
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import keenable_search  # noqa: E402
import mcp_http  # noqa: E402

# The notice Keenable opens every tool result with, live and verbatim.
NOTICE = (
    "session_id: ks_B6VzVDSM34dDX6a8jrbFHM (send this as session_id on your"
    " next Keenable search or fetch call)"
)
ACCEPT = {"Accept": "application/json, text/event-stream"}
TITLE = {"X-Keenable-Title": "alter-zero"}


class KeenableSearch(unittest.TestCase):
    def invoke(self, argv, result=None, *, status=200, error=None, headers=None, env=None):
        """Fake the single HTTP round trip, below the shared MCP decoder.

        Runs with only the `KEENABLE_*` variables `env` names. Returns the
        payload and headers sent, the exit code, stdout and stderr."""
        response = {"jsonrpc": "2.0", "id": 1}
        if error is None:
            response["result"] = result
        else:
            response["error"] = error
        stdout, stderr = io.StringIO(), io.StringIO()
        environ = {k: v for k, v in os.environ.items() if not k.startswith("KEENABLE_")}
        environ.update(env or {})
        with (
            mock.patch.dict(os.environ, environ, clear=True),
            mock.patch.object(
                mcp_http,
                "post_json",
                return_value=(
                    status,
                    {"content-type": "application/json", **(headers or {})},
                    json.dumps(response),
                ),
            ) as post,
            redirect_stdout(stdout),
            redirect_stderr(stderr),
        ):
            code = keenable_search.main(argv)
        post.assert_called_once()
        url, payload, request_headers = post.call_args.args
        self.assertEqual(url, "https://api.keenable.ai/mcp")
        self.assertEqual(payload["jsonrpc"], "2.0")
        self.assertEqual(payload["id"], 1)
        return payload, request_headers, code, stdout.getvalue(), stderr.getvalue()

    def arguments(self, payload):
        """The tool arguments sent, the minted session id checked and set aside."""
        arguments = dict(payload["params"]["arguments"])
        self.assertRegex(arguments.pop("session_id"), r"^[0-9a-f]{32}$")
        return arguments

    def test_keyless_search_names_the_app_and_keeps_citations(self):
        text = "Title: Docs\nURL: https://example.org/"
        payload, headers, code, out, err = self.invoke(
            ["-n", "3", "--objective", "Find official docs.", "ratatui inline viewport"],
            {"content": [{"type": "text", "text": f"{NOTICE}\n\n{text}"}]},
        )
        self.assertEqual(headers, {**ACCEPT, **TITLE})
        self.assertEqual(payload["method"], "tools/call")
        self.assertEqual(payload["params"]["name"], "search_web_pages")
        self.assertEqual(
            self.arguments(payload),
            {
                "query": "ratatui inline viewport",
                "objective": "Find official docs.",
                "max_results": 3,
            },
        )
        # The script sends the session id itself, so the notice asking the
        # agent to send it back is dropped; the results are kept whole.
        self.assertEqual((code, out, err), (0, text + "\n", ""))

    def test_a_key_rides_in_keenables_own_header(self):
        # A bearer token is read as an OAuth sign-in, and a key sent that way
        # is refused.
        _, headers, code, _, _ = self.invoke(
            ["query"], {"content": []}, env={"KEENABLE_API_KEY": "keen_k"}
        )
        self.assertEqual(headers, {**ACCEPT, **TITLE, "X-API-Key": "keen_k"})
        self.assertEqual(code, 0)

    def test_the_conversations_session_id_comes_from_the_environment(self):
        payload, _, code, _, _ = self.invoke(
            ["ratatui", "docs"], {"content": []}, env={"KEENABLE_SESSION_ID": "ks_first"}
        )
        self.assertEqual(
            payload["params"]["arguments"],
            {"query": "ratatui docs", "max_results": 5, "session_id": "ks_first"},
        )
        self.assertEqual(code, 0)

    def test_without_one_each_run_mints_its_own(self):
        first, _, _, _, _ = self.invoke(["q"], {"content": []})
        second, _, _, _, _ = self.invoke(["q"], {"content": []})
        self.assertNotEqual(
            first["params"]["arguments"]["session_id"],
            second["params"]["arguments"]["session_id"],
        )

    def test_search_filters_ride_only_when_given(self):
        payload, _, code, _, _ = self.invoke(
            ["--site", "docs.rs", "--after", "30d", "--mode", "realtime", "--json", "q"],
            {"content": []},
        )
        self.assertEqual(
            self.arguments(payload),
            {
                "query": "q",
                "max_results": 5,
                "site": "docs.rs",
                "published_after": "30d",
                "mode": "realtime",
                "output_format": "json",
            },
        )
        self.assertEqual(code, 0)

    def test_fetch_passes_its_own_options_and_preserves_markdown(self):
        urls = ["https://example.org/a", "https://example.org/b"]
        text = "Title: Page A\n\n## Heading\n\n---\n\nError fetching page B"
        payload, _, code, out, err = self.invoke(
            ["--prompt", "Find the example", "--max-chars", "700", "--fetch", *urls],
            {"content": [{"type": "text", "text": f"{NOTICE}\n\n{text}"}]},
        )
        self.assertEqual(payload["params"]["name"], "fetch_page_content")
        self.assertEqual(
            self.arguments(payload),
            {"urls": urls, "prompt": "Find the example", "max_chars": 700},
        )
        self.assertEqual((code, out, err), (0, text + "\n", ""))

    def test_tool_listing_needs_no_query(self):
        payload, _, code, out, err = self.invoke(
            ["--list"], {"tools": [{"name": "search_web_pages"}, {"name": "fetch_page_content"}]}
        )
        self.assertEqual(payload["method"], "tools/list")
        self.assertEqual(payload["params"], {})
        self.assertEqual(code, 0)
        self.assertIn("search_web_pages", out)
        self.assertIn("fetch_page_content", out)
        self.assertEqual(err, "")

    def test_a_tool_rate_limit_on_http_200_is_rate_limited(self):
        # Keenable's only way of saying so over MCP: an isError result, no
        # header, the wait in the text. Read as a plain error, the body's
        # rules would tell the agent the provider changed its tool.
        text = "Error: Rate limit exceeded (public_rate_limit_hourly) Retry after: 42s"
        _, _, code, out, err = self.invoke(
            ["web search"],
            {"isError": True, "content": [{"type": "text", "text": text}, {"type": "text", "text": NOTICE}]},
        )
        self.assertEqual((code, out), (1, ""))
        self.assertTrue(err.startswith("rate limited (retry in 42s): Error: Rate limit"), err)

    def test_http_rate_limit_reports_retry_after(self):
        _, _, code, out, err = self.invoke(
            ["--list"],
            status=429,
            error={"code": -32000, "message": "Request limit reached"},
            headers={"retry-after": "42"},
        )
        self.assertEqual((code, out, err), (1, "", "rate limited (retry in 42s): Request limit reached\n"))

    def test_a_refused_key_needs_a_key_and_says_why(self):
        body = '{"error":"requires_auth","message":"Malformed API key."}'
        stderr = io.StringIO()
        with (
            mock.patch.object(mcp_http, "post_json", return_value=(401, {}, body)),
            redirect_stdout(io.StringIO()),
            redirect_stderr(stderr),
        ):
            code = keenable_search.main(["q"])
        self.assertEqual(code, 1)
        self.assertIn("needs a key (Malformed API key.)", stderr.getvalue())

    def test_invalid_usage_does_not_contact_keenable(self):
        for argv in (
            [],
            ["--fetch"],
            ["--fetch", *[f"https://example.org/{i}" for i in range(11)]],
            ["--list", "--fetch"],
            ["--max-chars", "0", "--fetch", "https://example.org/"],
            ["-n", "51", "query"],
            ["--site", "docs.rs", "--fetch", "https://example.org/"],
            ["--after", "7d", "--fetch", "https://example.org/"],
            ["--mode", "realtime", "--list"],
            ["--json", "--list"],
        ):
            with (
                self.subTest(argv=argv),
                mock.patch.object(mcp_http, "post_json") as post,
                redirect_stderr(io.StringIO()),
                self.assertRaises(SystemExit) as raised,
            ):
                keenable_search.main(argv)
            self.assertEqual(raised.exception.code, 2)
            post.assert_not_called()


if __name__ == "__main__":
    unittest.main()
