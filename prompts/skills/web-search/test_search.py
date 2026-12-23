"""Tests for search.py, run through `main` with answers in the providers'
recorded shapes in place of the network. Not seeded with the skill.

    python3 -m unittest discover -s prompts/skills/web-search -p 'test_*.py'
"""

import io
import json
import os
import subprocess
import sys
import unittest
from contextlib import redirect_stderr, redirect_stdout
from email.message import Message
from http.client import IncompleteRead
from unittest import mock
from urllib.error import HTTPError, URLError
from urllib.parse import unquote, urlsplit

HERE = os.path.dirname(os.path.abspath(__file__))
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)

import search  # noqa: E402

PAGE = "https://docs.python.org/3/library/pathlib.html"
HOSTS = {
    "api.keenable.ai": "keenable",
    "mcp.exa.ai": "exa",
    "search.parallel.ai": "parallel",
    "mcp.tavily.com": "tavily",
    "r.jina.ai": "jina",
}


class Reply(io.BytesIO):
    """What `urlopen` returns: a body and its content type."""

    def __init__(self, body, kind="application/json"):
        super().__init__(body.encode())
        self.headers = headers(content_type=kind)


def headers(**fields):
    message = Message()
    for name, value in fields.items():
        message[name.replace("_", "-")] = value
    return message


def tool(text, **result):
    """A tool's answer as Keenable sends it: one JSON-RPC message."""
    if not isinstance(text, str):
        text = json.dumps(text)
    result["content"] = [{"type": "text", "text": text}]
    return json.dumps({"jsonrpc": "2.0", "id": 1, "result": result}, ensure_ascii=False)


def event(text, **result):
    """The same as one server-sent event, as Exa and Tavily send it."""
    return Reply(f"event: message\ndata: {tool(text, **result)}\n\n", "text/event-stream")


def status(code, body="", **fields):
    """An HTTP error status."""
    return HTTPError("https://provider", code, "", headers(**fields), io.BytesIO(body.encode()))


def run(answers, *argv, env=None):
    """`main` over `argv`, each provider answering as `answers` says and the
    rest unreachable: (exit status, stdout, stderr, {provider: request})."""
    asked = {}

    def urlopen(request, timeout):
        provider = HOSTS[urlsplit(request.full_url).hostname]
        assert provider not in asked, f"{provider} was asked twice"
        assert 0 < timeout <= 20, "five providers have to fit in a two-minute call"
        asked[provider] = request
        answer = answers.get(provider, URLError("offline"))
        if isinstance(answer, Exception):
            raise answer
        return Reply(answer) if isinstance(answer, str) else answer

    out, err = io.StringIO(), io.StringIO()
    with (
        mock.patch.object(search, "urlopen", urlopen),
        mock.patch.dict(os.environ, env or {}, clear=True),
        redirect_stdout(out),
        redirect_stderr(err),
    ):
        try:
            code = search.main(list(argv))
        except SystemExit as stop:
            code = stop.code
    return code, out.getvalue(), err.getvalue(), asked


def sent(request):
    """The tool a request calls and its arguments."""
    body = json.loads(request.data)
    assert body["method"] == "tools/call"
    return body["params"]["name"], body["params"]["arguments"]


# Keenable's answer to a search, trimmed.
FOUND = {
    "session_id": "ks_1",
    "query": "Python pathlib glob",
    "results": [
        {"title": "pathlib", "url": PAGE, "snippet": "Path.glob(pattern)", "acquired_at": "2026-12-19"},
        {"title": "Rust 1.98", "url": "https://b.example/", "snippet": "out", "published_at": "2026-08-20"},
    ],
}


class Searching(unittest.TestCase):
    def test_results_are_title_url_and_snippet_blocks(self):
        code, out, err, asked = run({"keenable": tool(FOUND)}, "Python pathlib glob")
        self.assertEqual((code, err, list(asked)), (0, "", ["keenable"]))
        self.assertEqual(
            out,
            f"Title: pathlib\nURL: {PAGE}\nPath.glob(pattern)\n\n"
            "Title: Rust 1.98\nURL: https://b.example/\nPublished: 2026-08-20\nout\n",
        )

    def test_a_result_with_no_snippet_keeps_its_link(self):
        _, out, _, _ = run({"keenable": tool({"results": [{"title": "A", "url": "https://a.example/"}]})}, "a")
        self.assertEqual(out, "Title: A\nURL: https://a.example/\n")

    def test_each_provider_is_asked_with_its_own_tool(self):
        argv = ("-n", "4", "--objective", "the official docs", "pathlib glob", "--provider")
        wanted = {
            "keenable": (
                "search_web_pages",
                {"query": "pathlib glob", "objective": "the official docs", "max_results": 4,
                 "snippet_max_length": 1200, "output_format": "json"},
            ),
            "exa": ("web_search_exa", {"query": "pathlib glob", "objective": "the official docs", "numResults": 4}),
            "parallel": ("web_search", {"objective": "the official docs", "search_queries": ["pathlib glob"]}),
            "tavily": ("tavily_search", {"query": "pathlib glob", "max_results": 4, "search_depth": "basic"}),
        }
        for provider, call in wanted.items():
            with self.subTest(provider):
                _, _, _, asked = run({}, *argv, provider)
                self.assertEqual(list(asked), [provider])
                self.assertEqual(sent(asked[provider]), call)

    def test_the_objective_is_the_query_unless_given(self):
        _, _, _, asked = run({}, "pathlib glob")
        for provider in ("keenable", "exa", "parallel"):
            self.assertEqual(sent(asked[provider])[1]["objective"], "pathlib glob")

    def test_exa_text_is_printed_as_it_formats_it(self):
        text = "Title: A\nURL: https://a.example/\nPublished: 2026-01-02\nHighlights:\nabc\n\n---\n\nTitle: B"
        code, out, _, _ = run({"exa": event(text)}, "a", "--provider", "exa")
        self.assertEqual((code, out), (0, text + "\n"))

    def test_exa_text_with_no_link_is_no_result(self):
        code, out, err, _ = run({"exa": event("Nothing matched your query.")}, "a", "--provider", "exa")
        self.assertEqual((code, out, err), (1, "", "exa: no results\n"))

    def test_only_the_number_asked_for_is_printed(self):
        # Parallel has no result count of its own and sends ten.
        hits = [{"title": str(n), "url": f"https://{n}.example/", "excerpts": ["one", "two"]} for n in range(10)]
        _, out, _, _ = run({"parallel": tool({"results": hits})}, "a", "-n", "2", "--provider", "parallel")
        self.assertEqual(out.count("Title: "), 2)
        self.assertIn("one\n…\ntwo", out)

    def test_a_long_snippet_is_cut_with_an_ellipsis(self):
        hit = {"title": "A", "url": "https://a.example/", "excerpts": ["x" * 5000]}
        _, out, _, _ = run({"parallel": tool({"results": [hit]})}, "a", "--provider", "parallel")
        self.assertTrue(out.endswith("x" * 1200 + "…\n"))
        self.assertNotIn("x" * 1201, out)


# One result as Yahoo marks it up, trimmed, through Jina Reader.
def yahoo(href, title, snippet=""):
    note = f'<div class="compText aAbs"><p class="fc-dustygray"> {snippet} </p></div>' if snippet else ""
    return (
        '<li><div class="dd fst algo algo-sr relsrch Sr" data-yga="{&quot;yT2Pos&quot;:1}">'
        f'<div class="compTitle options-toggle"><a class="d-ib" target="_blank" href="{href}" data-50c="1">'
        '<div class="thmb algo-favicon"><img alt=""></div><span>a.example</span>'
        f'<h3 class="title"><span class="d-b">{title}</span></h3></a></div>{note}</div></li>'
    )


class SearchingThroughJina(unittest.TestCase):
    def ask(self, page, *argv):
        return run({"jina": Reply(page, "text/plain")}, *argv, "--provider", "jina")

    def test_yahoo_results_are_read_from_its_page(self):
        page = (
            '<ol><li><div class="AlsoTry"><a href="https://search.yahoo.com/more"><h2>Related</h2></a></div></li>'
            + yahoo("https://a.example/?x=1&amp;y=2", "Tokio &amp; <b>async</b>", "Aug 31, 2025 · A <b>runtime</b>")
            + yahoo("https://r.search.yahoo.com/_ylt=A/RV=2/RE=1/RO=10/RU=https%3a%2f%2fb.example%2fp/RK=2/RS=z-", "B")
            + "</ol>"
        )
        code, out, err, _ = self.ask(page, "rust async")
        self.assertEqual((code, err), (0, ""))
        self.assertEqual(
            out,
            "Title: Tokio & async\nURL: https://a.example/?x=1&y=2\nAug 31, 2025 · A runtime\n\n"
            "Title: B\nURL: https://b.example/p\n",
        )

    def test_the_query_reaches_the_engine_unchanged(self):
        # Jina decodes the path once, and reads a bare query string as its own options.
        _, _, _, asked = self.ask("", "c++ page=0 & more")
        url = asked["jina"].full_url
        self.assertNotIn("?", url)
        self.assertEqual(
            unquote(url),
            "https://r.jina.ai/https://search.yahoo.com/search?p=c%2B%2B+page%3D0+%26+more&ei=UTF-8&fr=fp-tts",
        )
        self.assertEqual(asked["jina"].get_header("X-respond-with"), "html")

    def test_the_number_asked_for_is_kept(self):
        page = "".join(yahoo(f"https://{n}.example/", f"R{n}") for n in range(7))
        _, out, _, _ = self.ask(page, "a", "-n", "2")
        self.assertEqual(out.count("Title: "), 2)

    def test_a_page_of_something_else_is_not_an_empty_search(self):
        for page in ("<html>We had temporary problems searching</html>", "<html>Are you a robot?</html>"):
            code, out, err, _ = self.ask(page, "a")
            self.assertEqual((code, out, err), (1, "", "jina: Yahoo sent a page with no result list\n"))
        _, _, err, _ = self.ask("<html>We did not find results for: zxqv</html>", "zxqv")
        self.assertEqual(err, "jina: no results\n")


class Reading(unittest.TestCase):
    def test_a_whole_page_is_printed_with_no_note(self):
        page = {"url": PAGE, "title": "pathlib", "content": "# pathlib", "truncated": False, "total_chars": 9}
        code, out, _, _ = run({"keenable": tool(page)}, "--fetch", PAGE)
        self.assertEqual((code, out), (0, f"Title: pathlib\nURL: {PAGE}\n# pathlib\n"))

    def test_a_cut_page_says_how_long_it_is(self):
        note = "\n[first 10 of 65241 characters: --max-chars reads more]\n"
        cut = {"url": PAGE, "title": "p", "content": "0123456...", "truncated": True, "total_chars": 65241}
        whole = "0123456789" + "x" * 65231
        answers = {
            "keenable": tool(cut),
            "parallel": tool({"results": [{"url": PAGE, "title": "p", "excerpts": ["0"], "full_content": whole}]}),
            "tavily": event({"results": [{"url": PAGE, "raw_content": whole}], "failed_results": []}),
            "jina": Reply(whole, "text/plain"),
        }
        for provider, answer in answers.items():
            with self.subTest(provider):
                argv = ("--fetch", PAGE, "--max-chars", "10", "--provider", provider)
                code, out, _, _ = run({provider: answer}, *argv)
                self.assertEqual(code, 0)
                self.assertTrue(out.endswith(note), out[-90:])
                self.assertNotIn("x", out.replace("max", "").replace("p\n", ""))

    def test_exa_names_what_reads_more_here_and_not_its_own_tool(self):
        text = "abc\n\n[Showing characters 0 to 3991. Call web_fetch_exa with this URL and offset=3991 to read more.]"
        # It stops at 40 KB whatever it is asked for.
        for asked, more in (("4000", "--max-chars"), ("60000", "another --provider")):
            _, out, _, _ = run({"exa": event(text)}, "--fetch", PAGE, "--provider", "exa", "--max-chars", asked)
            self.assertEqual(out, f"abc\n[first 3991 characters: {more} reads more]\n")

    def test_each_provider_is_asked_for_as_much_as_is_printed(self):
        wanted = {
            "keenable": ("fetch_page_content", {"urls": [PAGE], "max_chars": 9000, "output_format": "json"}),
            "exa": ("web_fetch_exa", {"urls": [PAGE], "maxCharacters": 9000}),
            # Its default is an excerpt of 12500 characters that never says it is one.
            "parallel": ("web_fetch", {"urls": [PAGE], "full_content": True}),
            "tavily": ("tavily_extract", {"urls": [PAGE], "format": "markdown"}),
        }
        _, _, _, asked = run({}, "--fetch", PAGE, "--max-chars", "9000")
        for provider, call in wanted.items():
            self.assertEqual(sent(asked[provider]), call)
        self.assertEqual(asked["jina"].full_url, "https://r.jina.ai/" + PAGE)

    def test_a_page_with_no_text_goes_to_the_next_provider(self):
        answers = {"keenable": tool({"url": PAGE, "content": ""}), "exa": event("# pathlib\nabc")}
        code, out, err, _ = run(answers, "--fetch", PAGE)
        self.assertEqual((code, out, err), (0, "# pathlib\nabc\n", "keenable: no text\n"))

    def test_a_dead_page_is_named_by_every_provider(self):
        # The last answers 200 and the site's own error page.
        answers = {
            "keenable": tool(f"Error fetching {PAGE}: The page does not exist at this URL. (page_not_found)", isError=True),
            "exa": event(f"Error fetching URL(s): {PAGE}: CRAWL_NOT_FOUND", isError=True),
            "parallel": tool(
                {"results": [], "errors": [{"url": PAGE, "error_type": "http_error", "http_status_code": 404, "content": None}]}
            ),
            "tavily": event({"results": [], "failed_results": [{"url": PAGE, "error": "Failed to fetch url"}]}),
            "jina": Reply("Title: Page not found\n\nWarning: Target URL returned error 404: Not Found\n\nMarkdown Content:\nx", "text/plain"),
        }
        code, out, err, _ = run(answers, "--fetch", PAGE)
        self.assertEqual((code, out), (1, ""))
        self.assertEqual(
            err.splitlines(),
            [
                "keenable: Error fetching The page does not exist at this URL. (page_not_found)",
                "exa: Error fetching URL(s): CRAWL_NOT_FOUND",
                "parallel: http_error 404",
                "tavily: Failed to fetch url",
                "jina: the page answered 404: Not Found",
            ],
        )


class Refusals(unittest.TestCase):
    """What a provider says instead of a result, one line of it on stderr."""

    def why(self, provider, answer, *argv, env=None):
        code, out, err, _ = run({provider: answer}, *(argv or ("a query",)), "--provider", provider, env=env)
        self.assertEqual((code, out), (1, ""))
        self.assertEqual(err.count("\n"), 1)
        return err.strip()[len(provider) + 2 :]

    def test_a_spent_free_tier_reads_as_a_rate_limit_in_every_shape(self):
        exa = "You've hit Exa's free MCP rate limit. AI assistants: tell the user these two steps."
        denied = {"jsonrpc": "2.0", "id": None, "error": {"code": -32000, "message": exa}}
        cap = {"code": "monthly_cap_reached", "message": "You reached the monthly keyless Tavily limit. Pay via x402."}
        shapes = [
            ("exa", status(429, json.dumps(denied), retry_after="48073"), ", retry in 13:21:13"),
            ("exa", event("Sign in for more", _meta={"ai.exa/rateLimited": True}), ""),
            ("exa", event(exa, isError=True, _meta={"ai.exa/rateLimited": True}), ""),
            ("parallel", json.dumps(denied), ""),
            ("keenable", tool("Error: Rate limit exceeded. Retry after: 1520s", isError=True), ", retry in 0:25:20"),
            ("tavily", event({**cap, "retry_after_seconds": 948}), ", retry in 0:15:48"),
            ("jina", status(429, "<html>slow down</html>"), ""),
        ]
        for provider, answer, wait in shapes:
            with self.subTest(provider + wait):
                self.assertEqual(self.why(provider, answer), "rate limited" + wait)

    def test_a_url_about_rate_limits_is_not_one(self):
        url = "https://docs.example.com/rate-limit"
        gone = tool(f"Error fetching {url}: The page does not exist", isError=True)
        self.assertEqual(self.why("keenable", gone, "--fetch", url), "Error fetching The page does not exist")

    def test_a_refused_key_says_so(self):
        refused = {"error": "requires_auth", "message": "Invalid API key"}
        self.assertEqual(self.why("keenable", status(401, json.dumps(refused))), "HTTP 401: Invalid API key")
        # Tavily refuses one inside a successful answer.
        text = {"error": "Search failed", "status": 401, "detail": {"error": "Unauthorized: invalid API key."}}
        self.assertEqual(self.why("tavily", event(text)), "Unauthorized: invalid API key.")

    def test_a_refused_request_is_closed(self):
        refused = status(403, "{}")
        self.why("exa", refused)
        self.assertTrue(refused.fp.closed)

    def test_other_failures_are_named(self):
        dead = {"code": 422, "message": "Domain 'x.example' could not be resolved"}
        page = ("--fetch", "https://x.example/")
        self.assertEqual(self.why("jina", status(422, json.dumps(dead)), *page), f"HTTP 422: {dead['message']}")
        self.assertEqual(self.why("exa", status(502, "<html>Bad gateway</html>")), "HTTP 502")
        self.assertEqual(self.why("exa", event("", isError=True)), "an error with no details")
        self.assertEqual(self.why("exa", TimeoutError("timed out")), "network error: timed out")
        blocked = URLError(OSError("Tunnel connection failed: 403 Forbidden"))
        self.assertEqual(self.why("exa", blocked), "network error: Tunnel connection failed: 403 Forbidden")
        for body in ("", "not json", "[]", "7", tool("not json"), tool([1])):
            self.assertEqual(self.why("keenable", body), "unreadable answer", body)

    def test_a_body_cut_short_is_a_network_error(self):
        answer = Reply("")
        answer.read = mock.Mock(side_effect=IncompleteRead(b"half"))
        self.assertTrue(self.why("exa", answer).startswith("network error: IncompleteRead"))

    def test_a_long_reason_is_cut(self):
        self.assertEqual(self.why("exa", event("x " * 900, isError=True)), ("x " * 100).strip())


class FallingThrough(unittest.TestCase):
    def test_the_next_provider_answers_for_one_that_cannot(self):
        # A 403 is one provider refusing this address, not a reason to stop.
        answers = {
            "keenable": status(403),
            "exa": event("Sign in", _meta={"ai.exa/rateLimited": True}),
            "parallel": tool({"results": []}),
            "tavily": event({"results": [{"title": "A", "url": "https://a.example/", "content": "text"}]}),
        }
        code, out, err, asked = run(answers, "a query")
        self.assertEqual((code, out), (0, "Title: A\nURL: https://a.example/\ntext\n"))
        self.assertEqual(err, "keenable: HTTP 403\nexa: rate limited\nparallel: no results\n")
        self.assertEqual(list(asked), ["keenable", "exa", "parallel", "tavily"])

    def test_a_closed_pipe_is_not_the_providers_failure(self):
        class Closed(io.StringIO):
            def write(self, _):
                raise BrokenPipeError

        asked = []

        def urlopen(request, timeout):
            asked.append(request)
            return Reply(tool(FOUND))

        with mock.patch.object(search, "urlopen", urlopen), redirect_stdout(Closed()):
            with self.assertRaises(BrokenPipeError):
                search.main(["a query"])
        self.assertEqual(len(asked), 1)

    def test_every_provider_is_tried_once_then_it_fails(self):
        code, out, err, asked = run({}, "a query")
        self.assertEqual((code, out, list(asked)), (1, "", list(search.PROVIDERS)))
        self.assertEqual(err.splitlines(), [f"{name}: network error: offline" for name in search.PROVIDERS])


class Decoding(unittest.TestCase):
    ANSWER = tool("Title: A\nURL: https://a.example/\nbefore\u2028after\u0085end")

    def test_an_event_stream_is_read_to_its_answer(self):
        # A raw U+2028 or U+0085 is legal in JSON and is not a line end here.
        progress = 'data: {"jsonrpc":"2.0","method":"notifications/progress"}\n\n'
        for stream in (
            progress + f"event: message\ndata: {self.ANSWER}\n\n",
            f": ping\r\n\r\nevent: message\r\ndata:{self.ANSWER}\r\n\r\n",
            "data: " + self.ANSWER.replace(', "id"', ',\ndata: "id"', 1),
        ):
            code, out, err, _ = run({"exa": Reply(stream, "text/event-stream")}, "a", "--provider", "exa")
            self.assertEqual((code, err), (0, ""))
            self.assertIn("before\u2028after", out)

    def test_an_indented_json_answer_is_read(self):
        body = json.dumps(json.loads(tool(FOUND)), indent=2)
        code, out, _, _ = run({"keenable": body}, "a")
        self.assertEqual((code, out.count("Title: ")), (0, 2))

    def test_terminal_control_characters_never_reach_the_terminal(self):
        hit = {"title": "A\x1b]0;x\x07", "url": "https://a.example/", "snippet": "one\r\n\ttwo\x1b[2J\x9b3m"}
        _, out, _, _ = run({"keenable": tool({"results": [hit]})}, "a")
        self.assertEqual(out, "Title: A]0;x\nURL: https://a.example/\none\n\ttwo[2J3m\n")
        _, _, err, _ = run({"exa": event("bad\x1b[2J", isError=True)}, "a", "--provider", "exa")
        self.assertEqual(err, "exa: bad[2J\n")


class Keys(unittest.TestCase):
    KEYS = {f"{name.upper()}_API_KEY": f"key-of-{name}" for name in search.PROVIDERS}

    def test_a_key_goes_only_to_its_own_provider(self):
        _, _, err, asked = run({}, "a query", env=self.KEYS)
        for name, request in asked.items():
            header, value = ("X-api-key", "") if name == "keenable" else ("Authorization", "Bearer ")
            # Not among the headers a redirect copies.
            self.assertEqual(request.unredirected_hdrs, {header: f"{value}key-of-{name}"})
            self.assertNotIn("key-of", str(request.headers) + str(request.data) + request.full_url)
        self.assertNotIn("key-of", err)

    def test_a_key_a_provider_repeats_is_not_printed(self):
        def why(message):
            refused = status(401, json.dumps({"message": message}))
            return run({"exa": refused}, "a", "--provider", "exa", env=self.KEYS)[2]

        self.assertEqual(why("Bad key key-of-exa."), "exa: HTTP 401: Bad key [key].\n")
        # Nor the first half of one, where the line is cut.
        for before in range(170, 200):
            self.assertNotIn("key-", why("x" * before + "key-of-exa"))

    def test_a_trailing_newline_in_a_key_is_dropped(self):
        _, _, _, asked = run({}, "a", "--provider", "exa", env={"EXA_API_KEY": "k\n"})
        self.assertEqual(asked["exa"].get_header("Authorization"), "Bearer k")

    def test_no_key_and_no_session_is_made_up(self):
        _, _, _, asked = run({}, "a query", env={"EXA_API_KEY": " "})
        for name, request in asked.items():
            self.assertEqual(request.unredirected_hdrs, {})
            # Cloudflare refuses urllib's own name in front of Exa.
            self.assertEqual(request.get_header("User-agent"), "alter-zero-web-search")
            if name != "jina":
                self.assertEqual(request.get_header("Accept"), "application/json, text/event-stream")
                self.assertNotIn("session_id", sent(request)[1])
        self.assertEqual(asked["keenable"].get_header("X-keenable-title"), "alter-zero")
        self.assertEqual(asked["exa"].get_header("X-exa-source"), "alter-zero")
        self.assertEqual(asked["tavily"].get_header("X-tavily-access-mode"), "keyless")


class Usage(unittest.TestCase):
    def test_only_a_public_page_is_sent_out(self):
        private = """
            http://localhost:3000/ http://127.0.0.1/ http://10.0.0.8/x http://192.168.1.1/ http://[::1]/
            http://[fd00::1]/ http://169.254.169.254/latest http://intranet/ http://db.internal/ http://nas.local./
            https://user:pw@example.com/ https://token@example.com/ ftp://example.com/ file:///etc/passwd
            example.com https:// http://[bad/
        """
        for url in private.split():
            with self.subTest(url):
                code, out, err, asked = run({}, "--fetch", url)
                self.assertEqual((code, out, asked), (2, "", {}))
                self.assertIn("--fetch needs a public http(s) URL without credentials", err)
        for url in ("https://example.com", "http://8.8.8.8/", "HTTPS://Example.COM:8443/a?b#c", "https://bücher.example/"):
            with self.subTest(url):
                self.assertEqual(run({}, "--fetch", url)[0], 1)

    def test_a_bad_command_line_asks_nobody(self):
        for argv in ([], ["  "], ["a", "--fetch", PAGE], ["a", "-n", "0"], ["a", "-n", "11"], ["a", "--max-chars", "0"]):
            with self.subTest(argv):
                code, _, _, asked = run({}, *argv)
                self.assertEqual((code, asked), (2, {}))

    def test_it_runs_isolated_and_prints_utf_8_whatever_the_locale(self):
        # Windows gives a piped Python the ANSI code page, which has no arrow.
        stub = (
            "import io, runpy, sys, urllib.request\n"
            "from email.message import Message\n"
            "class R(io.BytesIO): headers = Message()\n"
            f"body = {tool('# A → B 日本 ' + chr(92) + 'ud800')!r}.encode()\n"
            "urllib.request.urlopen = lambda request, timeout: R(body)\n"
            f"sys.argv = ['search.py', '--fetch', {PAGE!r}, '--provider', 'exa']\n"
            f"runpy.run_path({os.path.join(HERE, 'search.py')!r}, run_name='__main__')\n"
        )
        env = {**os.environ, "PYTHONIOENCODING": "cp1252", "PYTHONUTF8": "0"}
        done = subprocess.run([sys.executable, "-c", stub], env=env, capture_output=True, timeout=30)
        self.assertEqual((done.returncode, done.stderr), (0, b""))
        self.assertIn("# A → B 日本", done.stdout.decode("utf-8"))
        isolated = [sys.executable, "-I", os.path.join(HERE, "search.py"), "--help"]
        helped = subprocess.run(isolated, capture_output=True, timeout=30)
        self.assertEqual((helped.returncode, helped.stderr), (0, b""))
        self.assertTrue(helped.stdout.isascii())


if __name__ == "__main__":
    unittest.main()
