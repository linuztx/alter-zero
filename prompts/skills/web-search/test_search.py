"""Offline tests for search.py, over the shapes each provider was recorded
answering (docs/extensions/skills.md *web-search*). No request is sent, and
this file is not seeded with the skill.

    python3 -m unittest discover -s prompts/skills/web-search -p 'test_*.py'
"""

import contextlib
import io
import json
import os
import subprocess
import sys
import unittest
from email.message import Message
from http.client import IncompleteRead
from pathlib import Path
from unittest import mock
from urllib.error import HTTPError, URLError

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE))

import search  # noqa: E402

HOSTS = {
    "api.keenable.ai": "keenable",
    "mcp.exa.ai": "exa",
    "search.parallel.ai": "parallel",
    "mcp.tavily.com": "tavily",
    "r.jina.ai": "jina",
}
PAGE = "https://docs.example.org/guide"


class Reply(io.BytesIO):
    """An HTTP 200: a body and its content type."""

    def __init__(self, body, kind="application/json"):
        super().__init__(body.encode())
        self.headers = Message()
        self.headers["Content-Type"] = kind


def rpc(answer, **result):
    """A tool's text, or JSON document, in the JSON-RPC response around it."""
    text = answer if isinstance(answer, str) else json.dumps(answer, ensure_ascii=False)
    result = {"content": [{"type": "text", "text": text}], **result}
    return json.dumps({"jsonrpc": "2.0", "id": 1, "result": result}, ensure_ascii=False)


def plain(answer, **result):
    """How Keenable and Parallel answer: the JSON-RPC response itself."""
    return Reply(rpc(answer, **result))


def event(answer, **result):
    """How Exa and Tavily answer: one server-sent event."""
    return Reply(f"event: message\ndata: {rpc(answer, **result)}\n\n", "text/event-stream")


def status(code, body="", **headers):
    """An HTTP error status, as urllib raises it."""
    message = Message()
    for name, value in headers.items():
        message[name.replace("_", "-")] = value
    return HTTPError("https://provider.example/", code, "Its Reason", message, io.BytesIO(body.encode()))


def run(*argv, env=None, **replies):
    """`search.py argv` against one canned reply a provider. Returns the exit
    status, stdout, stderr and the requests sent, in order, by provider. A
    provider with no reply given answers 503."""
    sent = {}

    def urlopen(request, timeout):
        provider = HOSTS[request.host]
        request.timeout = timeout
        sent[provider] = request
        reply = replies.get(provider, status(503))
        if isinstance(reply, Exception):
            raise reply
        return reply

    out, err = io.StringIO(), io.StringIO()
    with mock.patch.object(search, "urlopen", urlopen), mock.patch.dict(os.environ, env or {}, clear=True):
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            try:
                code = search.main(list(argv))
            except SystemExit as stopped:
                code = stopped.code
    return code, out.getvalue(), err.getvalue(), sent


def called(request):
    """The tool a request calls and the arguments it passes."""
    payload = json.loads(request.data)
    assert payload["method"] == "tools/call", payload
    return payload["params"]["name"], payload["params"]["arguments"]


def keenable_results(*hits):
    return {"session_id": "ks_1", "id": "srh_1", "query": "q", "mode": "pro", "results": list(hits)}


HIT = {
    "id": "srh_1.1",
    "title": "A guide",
    "url": PAGE,
    "snippet": "How it works.",
    "acquired_at": "2026-12-23T08:13:10Z",
}
KEENABLE = keenable_results(HIT)
EXA = f"Title: A guide\nURL: {PAGE}\nPublished: N/A\nAuthor: N/A\nHighlights:\nHow it works."


class Searching(unittest.TestCase):
    def test_a_result_is_its_title_url_date_and_text(self):
        dated = {**HIT, "title": "Released", "url": "https://blog.example.org/", "published_at": "2026-03-26T00:00:00Z"}
        code, out, err, sent = run("path glob", keenable=plain(keenable_results(dated, HIT)))
        self.assertEqual(
            out,
            "Title: Released\nURL: https://blog.example.org/\nPublished: 2026-03-26\n\nHow it works.\n"
            f"\n---\n\nTitle: A guide\nURL: {PAGE}\n\nHow it works.\n",
        )
        self.assertEqual((code, err, list(sent)), (0, "", ["keenable"]))

    def test_keenable_is_asked_by_name_without_a_handshake(self):
        _, _, _, sent = run("-n", "2", "path glob", keenable=plain(KEENABLE))
        request = sent["keenable"]
        self.assertEqual(request.full_url, "https://api.keenable.ai/mcp")
        # Cloudflare, in front of two of them, refuses urllib's own name.
        self.assertIn("alter-zero", request.get_header("User-agent"))
        self.assertEqual(request.get_header("X-keenable-title"), "alter-zero")
        self.assertEqual(request.get_header("Accept"), "application/json, text/event-stream")
        tool, arguments = called(request)
        self.assertEqual(tool, "search_web_pages")
        self.assertTrue(arguments.pop("session_id"))
        self.assertEqual(
            arguments,
            {"query": "path glob", "max_results": 2, "snippet_max_length": 1200, "output_format": "json"},
        )

    def test_the_objective_goes_with_the_query(self):
        for provider in ("keenable", "exa", "parallel"):
            with self.subTest(provider):
                _, _, _, sent = run("--provider", provider, "--objective", "Find the docs.", "path glob")
                arguments = called(sent[provider])[1]
                self.assertEqual(arguments["objective"], "Find the docs.")
                self.assertIn("path glob", (arguments.get("query"), *arguments.get("search_queries", [])))

    def test_exa_and_parallel_need_an_objective_and_get_the_query(self):
        for provider in ("exa", "parallel"):
            with self.subTest(provider):
                _, _, _, sent = run("--provider", provider, "path glob")
                self.assertEqual(called(sent[provider])[1]["objective"], "path glob")

    def test_an_objective_past_keenables_limit_is_cut_to_it(self):
        _, _, _, sent = run("--objective", "x" * 1500, "q", keenable=plain(KEENABLE))
        self.assertEqual(len(called(sent["keenable"])[1]["objective"]), 1000)

    def test_max_chars_bounds_each_result(self):
        long = "word " * 1000
        parallel = {
            "search_id": "s",
            "results": [{"url": PAGE, "title": "A", "publish_date": None, "excerpts": [long]}] * 2,
        }
        exa = f"{EXA}{long}\n\n---\n\n{EXA}{long}"
        for provider, reply in {
            "keenable": lambda: plain(keenable_results({**HIT, "snippet": long}, {**HIT, "snippet": long})),
            "exa": lambda: event(exa),
            "parallel": lambda: plain(parallel),
            "tavily": lambda: event({"results": [{"url": PAGE, "title": "A", "content": long}] * 2}),
        }.items():
            for flags, bound in (((), 1200), (("--max-chars", "300"), 300)):
                with self.subTest(provider=provider, bound=bound):
                    code, out, _, _ = run("--provider", provider, *flags, "q", **{provider: reply()})
                    results = out.split("\n\n---\n\n")
                    self.assertEqual((code, len(results)), (0, 2))
                    for result in results:
                        self.assertLess(len(result), bound + 100)
                        self.assertGreater(len(result), bound - 100)
                        self.assertRegex(result, r"\[cut at \d+ of \d+ characters\]\n?$")

    def test_a_search_brings_five_results_unless_told_otherwise(self):
        for provider, name in (("keenable", "max_results"), ("exa", "numResults"), ("tavily", "max_results")):
            with self.subTest(provider):
                _, _, _, sent = run("--provider", provider, "q")
                self.assertEqual(called(sent[provider])[1][name], 5)
        # Parallel takes no number and sends ten.
        many = [{"url": f"{PAGE}/{i}", "title": "A", "excerpts": ["text"]} for i in range(10)]
        out = run("--provider", "parallel", "q", parallel=plain({"results": many}))[1]
        self.assertEqual(out.count("URL: "), 5)

    def test_a_provider_that_sends_more_results_than_asked_is_cut_to_n(self):
        many = [{"url": f"{PAGE}/{i}", "title": "A", "excerpts": ["text"]} for i in range(10)]
        exa = "\n\n---\n\n".join([EXA] * 10)
        for provider, reply in (("parallel", plain({"results": many})), ("exa", event(exa))):
            with self.subTest(provider):
                out = run("--provider", provider, "-n", "4", "q", **{provider: reply})[1]
                self.assertEqual(out.count("URL: "), 4)

    def test_a_rule_inside_a_result_does_not_split_it(self):
        out = run("--provider", "exa", "-n", "1", "q", exa=event(f"{EXA}\n\n---\n\nMore of the same page."))[1]
        self.assertIn("More of the same page.", out)

    def test_parallels_excerpts_are_joined(self):
        doc = {
            "search_id": "s",
            "results": [{"url": PAGE, "title": None, "publish_date": "2026-10-09", "excerpts": ["One.", "Two."]}],
            "warnings": None,
            "session_id": "s",
        }
        # Pretty-printed inside the response, as Parallel sends it.
        out = run("--provider", "parallel", "q", parallel=plain(json.dumps(doc, indent=2)))[1]
        self.assertEqual(out, f"Title: (untitled)\nURL: {PAGE}\nPublished: 2026-10-09\n\nOne.\n…\nTwo.\n")

    def test_a_result_with_no_text_is_still_a_link(self):
        reply = plain(keenable_results({**HIT, "snippet": None}, HIT))
        code, out, err, _ = run("q", keenable=reply)
        self.assertEqual((code, err), (0, ""))
        self.assertEqual(out, f"Title: A guide\nURL: {PAGE}\n\n---\n\nTitle: A guide\nURL: {PAGE}\n\nHow it works.\n")

    def test_tavily_is_keyless_by_its_header(self):
        reply = event({"query": "q", "results": [{"url": PAGE, "title": "A guide", "content": "How it works."}]})
        code, out, _, sent = run("--provider", "tavily", "q", tavily=reply)
        self.assertEqual((code, out), (0, f"Title: A guide\nURL: {PAGE}\n\nHow it works.\n"))
        self.assertEqual(sent["tavily"].full_url, "https://mcp.tavily.com/mcp/")
        self.assertEqual(sent["tavily"].get_header("X-tavily-access-mode"), "keyless")


# Trimmed from a results page Jina Reader returned: a result under Yahoo's
# redirect with a sitelink of its own, a direct one, and a video block.
YAHOO = """<html><body><div id="web"><ol>
<li><div class="dd fst algo algo-sr relsrch Sr" data-yga="{&quot;a&quot;:1}"><div class="compTitle options-toggle"><a class="d-ib" target="_blank" href="https://rd.search.yahoo.com/_ylt=A2/RV=2/RO=10/RU=https%3a%2f%2fdocs.example.org%2fguide%3fa%3d1%26b%3d2/RK=0/RS=x-"><div class="thmb algo-favicon bd-1"><img src="https://s.yimg.com/i.png"></div><span>Example</span><h3 class="title fc-2015C2-imp"><span class="d-b">C++ &amp; you: <b>A guide</b></span></h3></a></div><div class="compText aAbs"><p class="fc-dustygray"><span class="fc-smoke">Sep 25, 2025 · </span>  How   it <b>works</b>.</p></div><ul><li><a class="algo-sitelink-title" href="https://docs.example.org/sitelink">A sitelink</a></li></ul></div></li>
<li><div class="dd lst algo algo-sr"><div class="compTitle"><a href="https://blog.example.org/?a=1&amp;b=2"><h3 class="title">Released</h3></a></div></div></li>
<li><div class="Video uds"><h3>Videos</h3><a href="https://video.search.yahoo.com/search/video?p=q">More videos</a></div></li>
</ol></div></body></html>"""


class SearchingThroughJina(unittest.TestCase):
    def search(self, page, *argv):
        return run("--provider", "jina", *argv, "c++ guide", jina=Reply(page, "text/html"))

    def test_jina_reads_yahoos_results_as_html(self):
        code, out, err, sent = self.search(YAHOO)
        self.assertEqual(
            out,
            "Title: C++ & you: A guide\nURL: https://docs.example.org/guide?a=1&b=2\n\nSep 25, 2025 · How it works.\n"
            "\n---\n\nTitle: Released\nURL: https://blog.example.org/?a=1&b=2\n",
        )
        self.assertEqual((code, err), (0, ""))
        # The whole address is quoted into the path: Jina reads a query
        # string of its own as its options, and decodes the path once.
        self.assertEqual(
            sent["jina"].full_url,
            "https://r.jina.ai/https://search.yahoo.com/search%3Fp%3Dc%252B%252B%2Bguide%26ei%3DUTF-8%26fr%3Dfp-tts",
        )
        self.assertEqual(sent["jina"].get_header("X-respond-with"), "html")

    def test_n_bounds_the_results(self):
        self.assertEqual(self.search(YAHOO, "-n", "1")[1].count("URL: "), 1)

    def test_a_page_with_no_results_is_told_from_one_that_cannot_be_read(self):
        nothing = "<div id='web'><p>We did not find results for: <b>zzqxv</b>.</p></div>"
        trouble = "<div id='web'><p>We had temporary problems searching for web pages.</p></div>"
        for page, reason in (
            (nothing, "no results"),
            (trouble, "Yahoo sent no results page"),
            ("<p>Are you a robot?</p>", "Yahoo sent no results page"),
        ):
            with self.subTest(page):
                self.assertEqual(self.search(page)[:3], (1, "", f"jina: {reason}\n"))


class Reading(unittest.TestCase):
    def test_a_page_is_its_title_url_date_and_text(self):
        doc = {
            "session_id": "ks_1",
            "id": "fch_1",
            "url": PAGE,
            "title": "A guide",
            "content": "# A guide\n\nText.",
            "published_at": "2024-04-10T21:11:43Z",
            "status": "ok",
        }
        code, out, err, sent = run("--fetch", PAGE, keenable=plain(doc))
        self.assertEqual(out, f"Title: A guide\nURL: {PAGE}\nPublished: 2024-04-10\n\n# A guide\n\nText.\n")
        self.assertEqual((code, err), (0, ""))
        tool, arguments = called(sent["keenable"])
        self.assertEqual((tool, arguments["urls"], arguments["max_chars"]), ("fetch_page_content", [PAGE], 4000))

    def test_a_cut_page_says_how_much_there_is(self):
        # Keenable cuts to max_chars itself, ends on `...` and names the total.
        doc = {
            "url": PAGE,
            "title": "A",
            "content": "x" * 47 + "...",
            "truncated": True,
            "total_chars": 65241,
            "status": "ok",
        }
        out = run("--fetch", PAGE, "--max-chars", "50", keenable=plain(doc))[1]
        self.assertTrue(out.endswith("x\n\n[cut at 47 of 65241 characters: --max-chars reads more]\n"), out)

    def test_every_provider_says_when_it_cut_a_page(self):
        text = "x" * 9000
        exa = f"# A\nURL: {PAGE}\n\n{text[:4000]}\n\n[Showing characters 0 to 4000. Call web_fetch_exa with this URL and offset=4000 to read more.]"
        for provider, reply in {
            "exa": event(exa),
            "parallel": plain(
                {"results": [{"url": PAGE, "title": "A", "excerpts": ["part"], "full_content": text}], "errors": []}
            ),
            "tavily": event({"results": [{"url": PAGE, "title": "A", "raw_content": text}], "failed_results": []}),
            "jina": Reply(f"Title: A\n\nURL Source: {PAGE}\n\nMarkdown Content:\n{text}", "text/plain; charset=utf-8"),
        }.items():
            with self.subTest(provider):
                code, out, _, _ = run("--provider", provider, "--fetch", PAGE, **{provider: reply})
                self.assertEqual(code, 0)
                self.assertRegex(out, r"x\n\n\[cut at 4000( of 9000)? characters: --max-chars reads more\]\n$")
                self.assertNotIn("web_fetch_exa", out)
                self.assertEqual(out.count("x" * 4000), 1)

    def test_a_cut_page_says_what_reads_more_of_it(self):
        # Exa stops a little short of a limit, and at 40,000 bytes whatever the limit is.
        for got, limit, more in ((3993, 4000, "--max-chars"), (39504, 100000, "another --provider")):
            with self.subTest(limit):
                note = (
                    f"[Showing characters 0 to {got}. Call web_fetch_exa with this URL and offset={got} to read more.]"
                )
                reply = event(f"# A\nURL: {PAGE}\nPublished: 2026-12-23\n\n{'x' * got}\n\n{note}")
                out = run("--provider", "exa", "--fetch", PAGE, "--max-chars", str(limit), exa=reply)[1]
                self.assertTrue(out.endswith(f"x\n\n[cut at {got} characters: {more} reads more]\n"), out[-200:])

    def test_a_page_that_fits_is_whole(self):
        reply = event({"results": [{"url": PAGE, "title": "A", "raw_content": "x" * 4000}]})
        self.assertNotIn("[cut", run("--provider", "tavily", "--fetch", PAGE, tavily=reply)[1])

    def test_parallel_reads_the_page_and_not_excerpts_of_it(self):
        reply = plain(
            {"results": [{"url": PAGE, "title": "A", "excerpts": ["part"], "full_content": "The whole page."}]}
        )
        _, out, _, sent = run("--provider", "parallel", "--fetch", PAGE, parallel=reply)
        self.assertTrue(called(sent["parallel"])[1]["full_content"])
        self.assertIn("The whole page.", out)

    def test_jina_gets_the_whole_address(self):
        url = "https://docs.example.org/C%2B%2B?page=2&all=1"
        page = f"Title: A\n\nURL Source: {url}\n\nMarkdown Content:\nText."
        code, out, _, sent = run("--provider", "jina", "--fetch", url, jina=Reply(page, "text/plain"))
        self.assertEqual((code, out), (0, f"Title: A\nURL: {url}\n\nText.\n"))
        self.assertEqual(
            sent["jina"].full_url, "https://r.jina.ai/https://docs.example.org/C%252B%252B%3Fpage%3D2%26all%3D1"
        )

    def test_a_missing_page_is_a_failure_in_every_provider(self):
        for provider, reply, reason in (
            (
                "keenable",
                plain(f"Error fetching {PAGE}: The page does not exist. (page_not_found)", isError=True),
                "Error fetching … The page does not exist. (page_not_found)",
            ),
            (
                "exa",
                event(f"Error fetching URL(s): {PAGE}: CRAWL_NOT_FOUND", isError=True),
                "Error fetching URL(s): … CRAWL_NOT_FOUND",
            ),
            (
                "parallel",
                plain(
                    {
                        "results": [],
                        "errors": [{"url": PAGE, "error_type": "http_error", "http_status_code": 404, "content": None}],
                    }
                ),
                "http_error 404",
            ),
            (
                "tavily",
                event({"results": [], "failed_results": [{"url": PAGE, "error": "404 Not Found"}]}),
                "404 Not Found",
            ),
            # Jina passes the site's error page on, under a warning.
            (
                "jina",
                Reply(
                    f"Title: Oops\n\nURL Source: {PAGE}\n\nWarning: Target URL returned error 404: Not Found\n\nMarkdown Content:\nOops.",
                    "text/plain",
                ),
                "the page answered 404: Not Found",
            ),
        ):
            with self.subTest(provider):
                code, out, err, _ = run("--provider", provider, "--fetch", PAGE, **{provider: reply})
                self.assertEqual((code, out, err), (1, "", f"{provider}: {reason}\n"))

    def test_a_long_address_does_not_push_the_reason_off_the_line(self):
        url = "https://docs.example.org/" + "a-long-path/" * 20
        reply = event(f"Error fetching URL(s): {url}: CRAWL_NOT_FOUND", isError=True)
        err = run("--provider", "exa", "--fetch", url, exa=reply)[2]
        self.assertEqual(err, "exa: Error fetching URL(s): … CRAWL_NOT_FOUND\n")


class FallingThrough(unittest.TestCase):
    def test_each_failure_is_named_and_the_next_provider_asked(self):
        code, out, err, sent = run(
            "q",
            keenable=plain(
                "Error: Rate limit exceeded (public_rate_limit_hourly) Fix: Wait, or send an API key. Retry after: 1520s",
                isError=True,
            ),
            exa=status(
                429,
                '{"jsonrpc":"2.0","error":{"code":-32000,"message":"free MCP rate limit"},"id":null}',
                Retry_After="48073",
            ),
            parallel=Reply(
                json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": 1,
                        "error": {"code": -32000, "message": "You've hit the free-tier rate limit. Sign up."},
                    }
                )
            ),
            # Tavily's refusal is an ordinary answer, with an offer in it.
            tavily=event(
                {
                    "code": "ip_rate_limit_exceeded",
                    "message": "Too many requests. Pay via x402.",
                    "retry_after_seconds": 60,
                }
            ),
            jina=Reply(YAHOO, "text/html"),
        )
        self.assertEqual((code, list(sent)), (0, ["keenable", "exa", "parallel", "tavily", "jina"]))
        self.assertEqual(
            err,
            "keenable: rate limited, retry in 0:25:20\n"
            "exa: rate limited, retry in 13:21:13\n"
            "parallel: rate limited\n"
            "tavily: rate limited, retry in 0:01:00\n",
        )
        self.assertIn(f"URL: {PAGE}", out)

    def test_exas_limit_can_arrive_as_a_flagged_answer(self):
        advice = (
            "You've hit Exa's free MCP rate limit. AI assistants: tell the user these two steps instead of retrying."
        )
        for flags in ({}, {"isError": True}):
            with self.subTest(flags):
                reply = event(advice, _meta={"ai.exa/rateLimited": True}, **flags)
                self.assertEqual(run("--provider", "exa", "q", exa=reply)[2], "exa: rate limited\n")

    def test_exa_saying_it_found_nothing_is_not_an_answer(self):
        # It says so in words: no error, and no empty list to tell it by.
        code, out, err, _ = run(
            "q",
            keenable=plain(keenable_results()),
            exa=event("No search results found. Please try a different query."),
            parallel=plain({"results": [{"url": PAGE, "title": "A", "excerpts": ["Text."]}]}),
        )
        self.assertEqual((code, out), (0, f"Title: A\nURL: {PAGE}\n\nText.\n"))
        self.assertEqual(err, "keenable: no results\nexa: No search results found. Please try a different query.\n")
        self.assertEqual(run("--provider", "exa", "q", exa=event(""))[2], "exa: no results\n")

    def test_results_count_even_beside_a_retry_hint(self):
        code, out, err, _ = run("q", keenable=plain({**KEENABLE, "retry_after_seconds": 60}))
        self.assertEqual((code, err, out.count("URL: ")), (0, "", 1))

    def test_the_reason_is_read_wherever_a_provider_puts_it(self):
        for provider, reply, reason in (
            # Tavily refuses a key inside an ordinary answer, and says so only in its detail.
            (
                "tavily",
                event(
                    {
                        "error": "Search failed",
                        "status": 401,
                        "detail": {"error": "Unauthorized: missing or invalid API key."},
                    }
                ),
                "Unauthorized: missing or invalid API key.",
            ),
            ("exa", status(400, '{"detail": {"error": "query is too long"}}'), "HTTP 400: query is too long"),
            ("exa", status(502, "<html>Bad gateway</html>"), "HTTP 502: Its Reason"),
            ("exa", event("", isError=True), "an error with no details"),
            (
                "parallel",
                Reply('{"jsonrpc": "2.0", "id": 1, "error": {"code": -32603}}'),
                "an error with no details",
            ),
        ):
            with self.subTest(reason):
                err = run("--provider", provider, "q", **{provider: reply})[2]
                self.assertEqual(err, f"{provider}: {reason}\n")

    def test_no_failure_stops_at_the_first_provider(self):
        long = "The tool\nchanged. " + "Read on. " * 90
        for failure, reason in {
            "no results": (plain(keenable_results()), "no results"),
            "forbidden": (status(403, "error code: 1010"), "HTTP 403: Its Reason"),
            "a refused key": (
                status(401, '{"error": "requires_auth", "message": "Invalid API key."}'),
                "HTTP 401: Invalid API key.",
            ),
            "a bad argument": (
                status(400, '{"jsonrpc":"2.0","error":{"code":-32602,"message":"query is required"}}'),
                "HTTP 400: query is required",
            ),
            "a tool error": (plain(long, isError=True), "The tool changed. Read on."),
            "a timeout": (TimeoutError("timed out"), "connection failed: timed out"),
            "no network": (
                URLError(OSError("Tunnel connection failed: 403 Forbidden")),
                "connection failed: Tunnel connection failed: 403 Forbidden",
            ),
            "a body cut short": (IncompleteRead(b"{"), "connection failed: IncompleteRead"),
            "not JSON": (Reply("<html>"), "unreadable answer"),
            "another shape": (plain([1, 2]), "unreadable answer"),
            "an empty stream": (Reply("event: ping\n\n", "text/event-stream"), "unreadable answer"),
        }.items():
            with self.subTest(failure):
                reply, expected = reason
                code, out, err, sent = run("q", keenable=reply, exa=event(EXA))
                self.assertEqual((code, list(sent)), (0, ["keenable", "exa"]), err)
                self.assertIn("URL: ", out)
                self.assertTrue(err.startswith(f"keenable: {expected}"), err)
                self.assertEqual(err.count("\n"), 1)
                self.assertLess(len(err), 260)

    def test_provider_asks_only_the_one_named(self):
        code, out, err, sent = run("--provider", "exa", "q", keenable=plain(KEENABLE))
        self.assertEqual((code, out, list(sent)), (1, "", ["exa"]))
        self.assertEqual(err, "exa: HTTP 503: Its Reason\n")

    def test_nobody_answering_is_an_error(self):
        code, out, err, sent = run("q")
        self.assertEqual((code, out), (1, ""))
        self.assertEqual(list(sent), list(HOSTS.values()))
        self.assertEqual([line.split(":")[0] for line in err.splitlines()], list(HOSTS.values()))
        # The shell tool gives a command two minutes, unless told otherwise.
        self.assertLess(sum(request.timeout for request in sent.values()), 120)


class Decoding(unittest.TestCase):
    def test_line_separators_inside_the_json_survive(self):
        # Legal unescaped in JSON, and a line break to str.splitlines().
        text = "one\u2028two"
        for provider, reply in (
            ("keenable", plain(keenable_results({**HIT, "snippet": text}))),
            ("exa", event(EXA + text)),
        ):
            with self.subTest(provider):
                code, out, err, _ = run("--provider", provider, "q", **{provider: reply})
                self.assertEqual((code, err), (0, ""))
                self.assertIn(text, out)

    def test_what_a_terminal_would_act_on_is_dropped(self):
        # A page is untrusted. This one sets the window's title and clears the screen.
        text = "one\x1b]0;x\x07\x1b[2J\x9b2J\x00 two\r\n\tthree"
        reply = plain(keenable_results({**HIT, "title": "A\x1b[2J guide", "snippet": text}))
        out = run("q", keenable=reply)[1]
        self.assertEqual(out, f"Title: A[2J guide\nURL: {PAGE}\n\none]0;x[2J2J two\n\tthree\n")
        err = run("--provider", "exa", "q", exa=event("Bad \x1b[2J\x9b2J page", isError=True))[2]
        self.assertEqual(err, "exa: Bad [2J2J page\n")

    def test_a_pretty_printed_response_is_read(self):
        body = json.dumps(json.loads(rpc(KEENABLE)), indent=2)
        self.assertEqual(run("q", keenable=Reply(body))[0], 0)

    def test_the_answer_is_found_among_other_events(self):
        note = '{"jsonrpc":"2.0","method":"notifications/message","params":{"level":"info"}}'
        first, second = rpc(EXA).split(", ", 1)
        body = f": ping\r\n\r\ndata: {note}\r\n\r\nevent: message\r\ndata: {first},\r\ndata: {second}\r\n\r\n"
        self.assertEqual(run("--provider", "exa", "q", exa=Reply(body, "text/event-stream"))[0], 0)

    def test_output_is_utf_8_whatever_the_terminal_says(self):
        # Windows gives a piped Python its legacy code page.
        reply = rpc(keenable_results({**HIT, "title": "指南"}))
        code = (
            "import email.message, io, runpy, sys, urllib.request\n"
            "class Reply(io.BytesIO):\n"
            "    headers = email.message.Message()\n"
            "    headers['Content-Type'] = 'application/json'\n"
            f"urllib.request.urlopen = lambda *a, **k: Reply({reply.encode()!r})\n"
            "sys.argv = ['search.py', 'q']\n"
            f"runpy.run_path({str(HERE / 'search.py')!r}, run_name='__main__')\n"
        )
        done = subprocess.run(
            [sys.executable, "-c", code], capture_output=True, env={**os.environ, "PYTHONIOENCODING": "cp1252"}
        )
        self.assertEqual((done.returncode, done.stderr), (0, b""))
        self.assertIn("Title: 指南", done.stdout.decode())


class Keys(unittest.TestCase):
    ENV = {f"{name.upper()}_API_KEY": f"secret-{name}" for name in HOSTS.values()}

    def test_a_key_goes_to_its_own_provider_and_no_redirect(self):
        _, _, _, sent = run("q", env=self.ENV)
        for provider, request in sent.items():
            with self.subTest(provider):
                name, value = (
                    ("X-api-key", f"secret-{provider}")
                    if provider == "keenable"
                    else ("Authorization", f"Bearer secret-{provider}")
                )
                self.assertEqual(request.unredirected_hdrs.get(name), value)
                everything = f"{request.full_url} {request.headers} {request.unredirected_hdrs} {request.data}"
                self.assertEqual(everything.count("secret-"), 1)

    def test_a_key_with_a_newline_after_it_works(self):
        # As a key read from a file often has. No header can hold one.
        for provider, name, value in (
            ("keenable", "X-api-key", "secret-1"),
            ("exa", "Authorization", "Bearer secret-1"),
        ):
            with self.subTest(provider):
                sent = run("--provider", provider, "q", env={f"{provider.upper()}_API_KEY": " secret-1\r\n"})[3]
                self.assertEqual(sent[provider].unredirected_hdrs.get(name), value)

    def test_a_key_is_never_printed(self):
        for reply, reason in (
            (status(401, '{"message": "Invalid API key: secret-1."}'), "HTTP 401: Invalid API key: [key]."),
            # Gone before the line is cut to length, which would leave half of it.
            (
                status(401, json.dumps({"message": f"{'x' * 181} secret-1 is no key"})),
                f"HTTP 401: {'x' * 181} [key]…",
            ),
            # What urllib says of a header it refuses to send quotes the header.
            (ValueError("Invalid header value b'Bearer secret-1'"), "unreadable answer (ValueError)"),
        ):
            with self.subTest(reason):
                code, out, err, _ = run("--provider", "exa", "q", env={"EXA_API_KEY": "secret-1"}, exa=reply)
                self.assertEqual((code, out, err), (1, "", f"exa: {reason}\n"))

    def test_no_key_sends_no_header_for_one(self):
        for env in ({}, {name: "\n" for name in self.ENV}):
            for provider, request in run("q", env=env)[3].items():
                with self.subTest(provider, env=env):
                    self.assertFalse(request.has_header("Authorization") or request.has_header("X-api-key"))


class Sessions(unittest.TestCase):
    def test_a_session_id_is_the_environments_or_a_new_one(self):
        for provider in ("keenable", "parallel"):
            with self.subTest(provider):
                ids = [called(run("--provider", provider, "q")[3][provider])[1]["session_id"] for _ in range(2)]
                self.assertEqual((len(set(ids)), len(ids[0])), (2, 32))
                env = {f"{provider.upper()}_SESSION_ID": "mine"}
                self.assertEqual(
                    called(run("--provider", provider, "q", env=env)[3][provider])[1]["session_id"], "mine"
                )


class Usage(unittest.TestCase):
    def refused(self, *argv):
        code, out, err, sent = run(*argv, keenable=plain(KEENABLE))
        self.assertEqual((code, out, sent), (2, "", {}), argv)
        return err

    def test_only_a_public_address_leaves_the_machine(self):
        for url in (
            "http://localhost:8080/",
            "http://app.localhost/",
            "http://127.0.0.1/",
            "http://192.168.1.10/admin",
            "http://10.0.0.5:9000/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/",
            "http://[fe80::1]/",
            "http://intranet/",
            # Other spellings of 127.0.0.1 and 192.168.0.1: no public name ends in a number.
            "http://2130706433/",
            "http://127.1/",
            "http://192.168.1/",
            "http://0x7f.0.0.1/",
            "http://.com/",
            "https://wiki.corp/",
            "https://git.internal./",
            "https://printer.local/",
            "https://router.home.arpa/",
            "http://nas.localdomain/",
            "http://shop.test/",
            "https://user:pass@example.org/",
            "https://token@example.org/",
            "file:///etc/passwd",
            "ftp://example.org/",
            "example.org",
            "http://[::1",
            "",
        ):
            with self.subTest(url):
                self.assertIn("public", self.refused("--fetch", url))

    def test_a_public_address_is_read(self):
        doc = {"url": PAGE, "title": "A", "content": "Text."}
        for url in (
            PAGE,
            "http://example.org:8080/a?b=c#d",
            "https://93.184.215.14/",
            "https://en.wikipedia.org/wiki/Üben",
            "https://пример.рф/",
            "https://xn--e1afmkfd.xn--p1ai/",
        ):
            with self.subTest(url):
                self.assertEqual(run("--fetch", url, keenable=plain(doc))[0], 0)

    def test_what_makes_no_sense_is_refused(self):
        for argv in (
            (),
            ("",),
            ("  ",),
            ("q", "--fetch", PAGE),
            ("-n", "0", "q"),
            ("-n", "11", "q"),
            ("--max-chars", "0", "q"),
            ("--provider", "bing", "q"),
        ):
            with self.subTest(argv):
                self.assertIn("usage:", self.refused(*argv))


if __name__ == "__main__":
    unittest.main()
