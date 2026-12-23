"""Search the public web or read one public page from the terminal. Standard library only."""

import argparse
import html
import ipaddress
import json
import os
import re
import sys
from datetime import timedelta
from http.client import HTTPException
from urllib.error import HTTPError
from urllib.parse import quote, unquote, urlencode, urlsplit
from urllib.request import Request, urlopen

PROVIDERS = ("keenable", "exa", "parallel", "tavily", "jina")
SNIPPET_CHARS = 1200
# All five providers have to fit inside one two-minute tool call.
TIMEOUT_SECS = 20


def key(provider):
    return os.environ.get(f"{provider.upper()}_API_KEY", "").strip()


class Refused(Exception):
    """A provider answered without a result: why, in one line."""

    def __init__(self, text):
        for secret in filter(None, map(key, PROVIDERS)):
            text = text.replace(secret, "[key]")
        # Without the links: one can fill the line, or be about rate limits itself.
        text = " ".join(re.sub(r"https?://\S+", "", text).split())
        if re.search(r"HTTP 429|rate.?limit", text, re.I):
            wait = re.search(r"retry after:? (\d{1,7})", text, re.I)
            text = "rate limited" + (f", retry in {timedelta(seconds=int(wait[1]))}" if wait else "")
        super().__init__(text[:200].strip() or "an error with no details")


def said(doc):
    """The sentence an error document carries, wherever its provider keeps it."""
    if isinstance(doc, dict):
        return next(filter(None, (said(doc.get(name)) for name in ("message", "detail", "error", "title"))), "")
    return doc if isinstance(doc, str) else ""


def request(provider, url, headers, payload=None):
    """The content type and text `provider` answers with."""
    data = json.dumps(payload).encode() if payload else None
    req = Request(url, data, {"User-Agent": "alter-zero-web-search", **headers})
    if secret := key(provider):
        # Unredirected: a key is for its own provider and no host it points to.
        if provider == "keenable":
            req.add_unredirected_header("X-API-Key", secret)
        else:
            req.add_unredirected_header("Authorization", f"Bearer {secret}")
    try:
        with urlopen(req, timeout=TIMEOUT_SECS) as reply:
            return reply.headers.get_content_type(), reply.read(2**22).decode("utf-8", "replace")
    except HTTPError as error:
        with error:
            body = error.read(2**16)
        try:
            why = said(json.loads(body))
        except ValueError:
            why = ""  # an HTML error page
        wait = error.headers.get("Retry-After")
        raise Refused(": ".join(filter(None, (f"HTTP {error.code}", why, wait and f"retry after {wait}")))) from None


def call(provider, url, tool, arguments, headers=None):
    """The text one MCP tool answers with. These servers need no handshake and no session."""
    kind, body = request(provider, url, {
        "Accept": "application/json, text/event-stream", "Content-Type": "application/json", **(headers or {}),
    }, {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments}})
    messages = [body]
    if kind == "text/event-stream":
        # Not `splitlines`, which also breaks at a U+2028 inside the JSON.
        events = re.split(r"\r?\n\r?\n", body)
        messages = filter(None, (
            "\n".join(line[5:] for line in re.split(r"\r?\n", event) if line.startswith("data:")) for event in events
        ))
    for reply in map(json.loads, messages):
        if reply.get("error"):
            raise Refused(said(reply))
        if "result" not in reply:
            continue
        result = reply["result"]
        text = "\n".join(part["text"] for part in result["content"] if part["type"] == "text")
        if (result.get("_meta") or {}).get("ai.exa/rateLimited"):
            raise Refused("rate limit")
        if result.get("isError"):
            raise Refused(text)
        return text
    raise ValueError("no answer in the stream")


def cut(page, limit, length=0):
    """`page` within `limit` characters, saying how long all of it is."""
    length = max(length, len(page))
    if length <= limit:
        return page
    return f"{page[:limit]}\n[first {limit} of {length} characters: --max-chars reads more]"


def blocks(text, field, args):
    """The results, or the page, in a provider's JSON document."""
    doc = json.loads(text)
    hits = doc.get("results", [doc] if "url" in doc else [])
    if not hits:
        if wait := doc.get("retry_after_seconds"):
            raise Refused(f"rate limit, retry after {wait}")
        if missed := doc.get("errors") or doc.get("failed_results"):
            raise Refused(" ".join(str(value) for name, value in missed[0].items() if value and name != "url"))
        if why := said(doc):
            raise Refused(why)
    found = []
    for hit in hits[:args.n]:
        body = hit.get(field) or ""
        if isinstance(body, list):
            body = "\n…\n".join(body)
        if args.fetch:
            body = cut(body, args.max_chars, hit.get("total_chars") or 0)
            if not body:
                continue
        elif len(body) > SNIPPET_CHARS:
            body = body[:SNIPPET_CHARS] + "…"
        heading = f"Title: {hit.get('title') or '(untitled)'}\nURL: {hit['url']}"
        if date := hit.get("published_at") or hit.get("publish_date"):
            heading += f"\nPublished: {date}"
        found.append(f"{heading}\n{body}".rstrip())
    return "\n\n".join(found)


def plain(markup):
    return " ".join(html.unescape(re.sub(r"<[^>]*>", "", markup)).split())


def jina(args):
    """Jina Reader reads pages only, so a search reads Yahoo's: DuckDuckGo and most others show it a bot check."""
    url = args.fetch
    if not url:
        url = "https://search.yahoo.com/search?" + urlencode({"p": args.query, "ei": "UTF-8", "fr": "fp-tts"})
    headers = {} if args.fetch else {"X-Respond-With": "html"}
    # Quoted whole: Jina takes a bare query string for its own options.
    _, page = request("jina", "https://r.jina.ai/" + quote(url, safe=":/"), headers)
    if args.fetch:
        if dead := re.search(r"^Warning: Target URL returned error (.+)", page, re.M):
            raise Refused(f"the page answered {dead[1]}")
        return cut(page, args.max_chars)
    found = []
    for block in re.split(r'<div class="(?:[^"]*\s)?algo[\s"]', page)[1:]:
        link = re.search(r'<a\b[^>]*?\shref="([^"]+)"[^>]*>.*?<h3\b[^>]*>(.*?)</h3>', block, re.S)
        if not link:
            continue
        href = html.unescape(link[1])
        moved = re.search(r"/RU=([^/]+)", href)
        note = re.search(r'<div class="compText\b[^>]*>(.*?)</div>', block, re.S)
        heading = f"Title: {plain(link[2])}\nURL: {unquote(moved[1]) if moved else href}"
        found.append(f"{heading}\n{plain(note[1]) if note else ''}".rstrip())
    if not found and "We did not find results" not in page:
        raise Refused("Yahoo sent a page with no result list")
    return "\n\n".join(found[:args.n])


def lookup(provider, args):
    """What one provider answers: results for a query, or the text of a page."""
    query, url, objective = args.query, args.fetch, args.objective or args.query
    if provider == "keenable":
        tool, arguments = ("fetch_page_content", {"urls": [url], "max_chars": args.max_chars}) if url else (
            "search_web_pages",
            {"query": query, "objective": objective, "max_results": args.n, "snippet_max_length": SNIPPET_CHARS},
        )
        text = call(provider, "https://api.keenable.ai/mcp", tool, {**arguments, "output_format": "json"}, {
            "X-Keenable-Title": "alter-zero",
        })
        return blocks(text, "content" if url else "snippet", args)
    if provider == "exa":
        tool, arguments = ("web_fetch_exa", {"urls": [url], "maxCharacters": args.max_chars}) if url else (
            "web_search_exa", {"query": query, "objective": objective, "numResults": args.n},
        )
        text = call(provider, "https://mcp.exa.ai/mcp", tool, arguments, {"x-exa-source": "alter-zero"})
        if not url:
            return text if "URL: " in text else ""
        # A cut page closes by pointing at Exa's own tool, and it stops at 40 KB whatever it is asked for.
        if note := re.search(r"\s*\[Showing characters 0 to (\d+)\.[^\]]*\]\s*$", text):
            more = "--max-chars" if int(note[1]) > 0.9 * args.max_chars else "another --provider"
            text = f"{text[:note.start()]}\n[first {note[1]} characters: {more} reads more]"
        return text
    if provider == "parallel":
        # Without `full_content` a long page stops at 12500 characters and never says so.
        tool, arguments = ("web_fetch", {"urls": [url], "full_content": True}) if url else (
            "web_search", {"objective": objective, "search_queries": [query]},
        )
        text = call(provider, "https://search.parallel.ai/mcp", tool, arguments)
        return blocks(text, "full_content" if url else "excerpts", args)
    if provider == "tavily":
        tool, arguments = ("tavily_extract", {"urls": [url], "format": "markdown"}) if url else (
            "tavily_search", {"query": query, "max_results": args.n, "search_depth": "basic"},
        )
        text = call(provider, "https://mcp.tavily.com/mcp/", tool, arguments, {"X-Tavily-Access-Mode": "keyless"})
        return blocks(text, "raw_content" if url else "content", args)
    return jina(args)


def is_public(url):
    """Whether anyone could open `url`. It goes to every provider, so an internal one never leaves."""
    try:
        parts = urlsplit(url)
        host = (parts.hostname or "").rstrip(".")
    except ValueError:
        return False
    if parts.scheme not in ("http", "https") or parts.username is not None:
        return False
    try:
        return ipaddress.ip_address(host).is_global
    except ValueError:
        return "." in host and not host.endswith((".local", ".localhost", ".internal", ".lan"))


def printable(text):
    """`text` without the control characters that would drive the terminal it is printed on."""
    return re.sub(r"[\x00-\x08\x0b-\x1f\x7f-\x9f]", "", text)


def main(argv=None):
    parser = argparse.ArgumentParser(description="Search the public web or read one public page.")
    target = parser.add_mutually_exclusive_group(required=True)
    target.add_argument("query", nargs="?", help="what to search for, quoted")
    target.add_argument("--fetch", metavar="URL", help="read this page or PDF instead")
    parser.add_argument("-n", type=int, default=3, metavar="N", help="search results, 1 to 10 (default: 3)")
    parser.add_argument("--objective", metavar="TEXT", help="what a useful search result should say")
    parser.add_argument("--max-chars", type=int, default=4000, metavar="N", help="how much of a page (default: 4000)")
    parser.add_argument("--provider", choices=PROVIDERS, help="use only this provider")
    args = parser.parse_args(argv)
    if args.fetch is not None and not is_public(args.fetch):
        parser.error("--fetch needs a public http(s) URL without credentials")
    if args.query is not None and not args.query.strip():
        parser.error("the query is empty")
    if not 1 <= args.n <= 10 or args.max_chars < 1:
        parser.error("-n takes 1 to 10, and --max-chars at least 1")
    for provider in [args.provider] if args.provider else PROVIDERS:
        try:
            text = lookup(provider, args)
        except Refused as refused:
            why = str(refused)
        except (OSError, HTTPException) as error:
            why = f"network error: {getattr(error, 'reason', None) or error}"
        except (AttributeError, KeyError, TypeError, ValueError):
            why = "unreadable answer"
        else:
            if text:
                print(printable(text))
                return 0
            why = "no text" if args.fetch else "no results"
        print(printable(f"{provider}: {why}"), file=sys.stderr)
    return 1


if __name__ == "__main__":
    # A pipe on Windows has the ANSI code page, which cannot print most pages.
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8", errors="replace")
    sys.exit(main())
