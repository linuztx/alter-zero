"""Offline tests for the web-search skill's Keenable MCP client."""

import io
import json
import unittest
from contextlib import redirect_stderr, redirect_stdout
from unittest import mock

import keenable_search
import mcp_http


class KeenableSearch(unittest.TestCase):
    def invoke(self, argv, result=None, *, status=200, error=None, headers=None):
        """Fake the single HTTP round trip, below the shared MCP decoder."""
        response = {"jsonrpc": "2.0", "id": 1}
        if error is None:
            response["result"] = result
        else:
            response["error"] = error
        stdout, stderr = io.StringIO(), io.StringIO()
        with (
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
        self.assertEqual(request_headers, {"Accept": "application/json, text/event-stream"})
        self.assertEqual(payload["jsonrpc"], "2.0")
        self.assertEqual(payload["id"], 1)
        return payload, code, stdout.getvalue(), stderr.getvalue()

    def test_keyless_search_preserves_citations_and_returned_session(self):
        text = "session_id: ks_next (reuse it)\n\nTitle: Docs\nURL: https://example.org/"
        with mock.patch.dict("os.environ", {"KEENABLE_API_KEY": "do-not-send"}):
            payload, code, out, err = self.invoke(
                ["-n", "3", "--objective", "Find official docs.", "ratatui inline viewport"],
                {"content": [{"type": "text", "text": text}]},
            )
        self.assertEqual(payload["method"], "tools/call")
        self.assertEqual(
            payload["params"],
            {
                "name": "search_web_pages",
                "arguments": {
                    "query": "ratatui inline viewport",
                    "objective": "Find official docs.",
                    "max_results": 3,
                },
            },
        )
        self.assertEqual((code, out, err), (0, text + "\n", ""))

    def test_followup_search_reuses_the_tool_session_and_has_a_small_default(self):
        payload, code, _, _ = self.invoke(
            ["--session-id", "ks_first", "ratatui", "docs"], {"content": []}
        )
        self.assertEqual(
            payload["params"]["arguments"],
            {"query": "ratatui docs", "max_results": 5, "session_id": "ks_first"},
        )
        self.assertEqual(code, 0)

    def test_fetch_passes_its_own_options_and_preserves_markdown(self):
        urls = ["https://example.org/a", "https://example.org/b"]
        text = "session_id: ks_next\n\nTitle: Page A\n\n## Heading\n\n---\n\nError fetching page B"
        payload, code, out, err = self.invoke(
            ["--session-id", "ks_first", "--prompt", "Find the example", "--max-chars", "700", "--fetch", *urls],
            {"content": [{"type": "text", "text": text}]},
        )
        self.assertEqual(payload["method"], "tools/call")
        self.assertEqual(
            payload["params"],
            {
                "name": "fetch_page_content",
                "arguments": {
                    "urls": urls,
                    "prompt": "Find the example",
                    "max_chars": 700,
                    "session_id": "ks_first",
                },
            },
        )
        self.assertEqual((code, out, err), (0, text + "\n", ""))

    def test_tool_listing_is_keyless_and_needs_no_query(self):
        payload, code, out, err = self.invoke(
            ["--list"], {"tools": [{"name": "search_web_pages"}, {"name": "fetch_page_content"}]}
        )
        self.assertEqual(payload["method"], "tools/list")
        self.assertEqual(payload["params"], {})
        self.assertEqual(code, 0)
        self.assertIn("search_web_pages", out)
        self.assertIn("fetch_page_content", out)
        self.assertEqual(err, "")

    def test_tool_rate_limit_is_an_error_even_on_http_200(self):
        text = "Public rate limit reached. Retry after: 42s"
        _, code, out, err = self.invoke(
            ["web search"], {"isError": True, "content": [{"type": "text", "text": text}]}
        )
        self.assertEqual((code, out), (1, ""))
        self.assertIn(text, err)

    def test_http_rate_limit_reports_retry_after(self):
        _, code, out, err = self.invoke(
            ["--list"],
            status=429,
            error={"code": -32000, "message": "Request limit reached"},
            headers={"retry-after": "42"},
        )
        self.assertEqual((code, out, err), (1, "", "rate limited (retry in 42s): Request limit reached\n"))

    def test_invalid_usage_does_not_contact_keenable(self):
        for argv in (
            [],
            ["--fetch"],
            ["--fetch", *[f"https://example.org/{i}" for i in range(11)]],
            ["--list", "--fetch"],
            ["--max-chars", "0", "--fetch", "https://example.org/"],
            ["-n", "51", "query"],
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
