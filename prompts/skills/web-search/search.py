"""Search the public web, or read one public page, from the terminal.

    python3 search.py -n 3 --objective 'Find the official docs for Path.glob' 'Python pathlib glob'
    python3 search.py --fetch 'https://docs.python.org/3/library/pathlib.html'

Standard library only, and no API key needed. The providers are asked in turn
until one answers, and stderr says why each one before it did not. Exit status:
0 for an answer, 1 when nobody gave one, 2 for a usage error.

docs/extensions/skills.md *web-search* records what each provider was seen to
answer; test_search.py, beside this file in the repository, holds it to that.
"""

import argparse
import html
import json
import os
import re
import sys
from datetime import timedelta
from http.client import HTTPException
from ipaddress import ip_address
from textwrap import shorten
from urllib.error import HTTPError
from urllib.parse import quote, unquote, urlencode, urlsplit
from urllib.request import Request, urlopen
from uuid import uuid4

APP = "alter-zero"
BETWEEN_RESULTS = "\n\n---\n\n"
# Top-level names no public page has. Nothing under them is sent to a provider.
PRIVATE = set("arpa corp home internal intranet lan local localdomain localhost private test".split())


class Failed(Exception):
    """Why a provider gave no answer."""


def limited(seconds=None):
    """A free quota that is spent, and when it is back where the provider says.
    Never its own words: they are an offer to sign up or pay."""
    wait = f", retry in {timedelta(seconds=int(seconds))}" if str(seconds).isdigit() else ""
    return Failed(f"rate limited{wait}")


def complaint(reply):
    """What an error answer says is wrong, wherever its provider puts it."""
    if isinstance(reply, dict):
        return next(filter(None, (complaint(reply.get(name)) for name in ("message", "detail", "error"))), "")
    return reply if isinstance(reply, str) else ""


def refused(error):
    """An HTTP error status, with the provider's message where it sent one."""
    if error.code == 429:
        return limited(error.headers.get("Retry-After"))
    try:
        reason = complaint(json.loads(error.read(2**16)))
    except (ValueError, OSError, HTTPException):
        reason = ""
    return Failed(f"HTTP {error.code}: {reason or error.reason}")


def key(provider):
    """The key set for a provider, without the newline one read from a file keeps."""
    return os.environ.get(f"{provider.upper()}_API_KEY", "").strip()


def request(provider, url, headers, payload=None, timeout=20):
    """The content type and text of an answer. Every provider timing out in turn
    has to fit the two minutes a command gets."""
    data = json.dumps(payload).encode() if payload else None
    req = Request(url, data, {"User-Agent": f"{APP}-web-search", **headers})
    if secret := key(provider):
        name, value = ("X-API-Key", secret) if provider == "keenable" else ("Authorization", f"Bearer {secret}")
        # Unredirected: a redirect must not carry the key to another host.
        req.add_unredirected_header(name, value)
    try:
        with urlopen(req, timeout=timeout) as reply:
            return reply.headers.get_content_type(), reply.read(2**22).decode("utf-8", "replace")
    except HTTPError as error:
        raise refused(error) from None
    except (OSError, HTTPException) as error:
        raise Failed(f"connection failed: {getattr(error, 'reason', None) or error}") from None


def response(kind, body):
    """The JSON-RPC response in a body: the body itself, or one event of a stream."""
    messages = [body]
    if kind == "text/event-stream":
        # Not splitlines(): that also breaks at U+2028, which JSON holds as it is.
        events = re.sub(r"\r\n?", "\n", body).split("\n\n")
        messages = ["\n".join(line[5:] for line in event.split("\n") if line.startswith("data:")) for event in events]
    for message in filter(None, messages):
        reply = json.loads(message)
        if "result" in reply or "error" in reply:
            return reply
    raise Failed("unreadable answer")


def call(provider, url, tool, arguments, headers=None):
    """The text a tool of a hosted MCP server answers. One POST: none of these
    servers asks for a handshake first."""
    headers = {"Accept": "application/json, text/event-stream", "Content-Type": "application/json", **(headers or {})}
    params = {"name": tool, "arguments": arguments}
    payload = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params}
    reply = response(*request(provider, url, headers, payload))
    result = reply.get("result") or {}
    text = "\n".join(part["text"] for part in result.get("content") or [] if part.get("type") == "text")
    error = ""
    if reply.get("error") or result.get("isError"):
        error = complaint(reply) or text or "an error with no details"
    if "rate limit" in error.lower() or (result.get("_meta") or {}).get("ai.exa/rateLimited"):
        wait = re.search(r"retry after: *(\d+)", error, re.I)
        raise limited(wait and wait[1])
    if error:
        raise Failed(error)
    return text


def session(provider):
    """The id a provider groups calls by: the environment's, else a new one."""
    return os.environ.get(f"{provider.upper()}_SESSION_ID") or uuid4().hex


def cut(text, args, total=0, more=False):
    """`text` within the limit, saying so when that, or the provider, cut it."""
    text = text.strip()
    if not more and len(text) <= args.max_chars:
        return text
    total = total or (0 if more else len(text))
    text = text[: args.max_chars].rstrip()
    note = f"cut at {len(text)}{f' of {total}' if total else ''} characters"
    if args.fetch:  # A search result's page is there to open instead.
        # A provider that stopped well short of the limit has no more to send.
        note += f": {'--max-chars' if len(text) > 0.9 * args.max_chars else 'another --provider'} reads more"
    return f"{text}\n\n[{note}]"


def heading(title, url, date=None):
    lines = [f"Title: {title or '(untitled)'}", f"URL: {url}"]
    if date:
        lines.append(f"Published: {date[:10]}")
    return "\n".join(lines)


def render(text, field, args):
    """A JSON answer as text: the results found, or the page read."""
    reply = json.loads(text)
    blocks = []
    # Keenable sends the one page it was asked for by itself, not in a list.
    for doc in reply.get("results", [reply] if "url" in reply else [])[: args.n]:
        body = doc.get(field) or ""
        if isinstance(body, list):
            body = "\n…\n".join(body)
        more = doc.get("truncated", False)
        body = cut(body[:-3] if more else body, args, doc.get("total_chars", 0), more)
        date = doc.get("published_at") or doc.get("publish_date")
        # A result with no text is still a link to open. A page with none was not read.
        if body or not args.fetch:
            blocks.append(f"{heading(doc.get('title'), doc['url'], date)}\n\n{body}".rstrip())
    if blocks:
        return BETWEEN_RESULTS.join(blocks)
    if "retry_after_seconds" in reply:
        raise limited(reply["retry_after_seconds"])
    unread = reply.get("errors") or reply.get("failed_results")
    if unread:
        raise Failed(" ".join(str(value) for name, value in unread[0].items() if value and name != "url"))
    if reason := complaint(reply):
        raise Failed(reason)
    return ""


def keenable(args):
    if args.fetch:
        tool, field, arguments = "fetch_page_content", "content", {"urls": [args.fetch], "max_chars": args.max_chars}
    else:
        tool, field, arguments = "search_web_pages", "snippet", {"query": args.query, "max_results": args.n}
        arguments["snippet_max_length"] = min(max(args.max_chars, 180), 10000)
        if args.objective:
            arguments["objective"] = args.objective[:1000]
    arguments.update(session_id=session("keenable"), output_format="json")
    text = call("keenable", "https://api.keenable.ai/mcp", tool, arguments, {"X-Keenable-Title": APP})
    return render(text, field, args)


def exa(args):
    url, headers = "https://mcp.exa.ai/mcp", {"x-exa-source": APP}
    if args.fetch:
        text = call("exa", url, "web_fetch_exa", {"urls": [args.fetch], "maxCharacters": args.max_chars}, headers)
        head, _, body = text.partition("\n\n")
        body, more = re.subn(r"\s*\[Showing characters [^\]]*\]\s*$", "", body)
        return body and f"{head}\n\n{cut(body, args, more=bool(more))}"
    arguments = {"query": args.query, "numResults": args.n, "objective": args.objective or args.query}
    text = call("exa", url, "web_search_exa", arguments, headers)
    if "URL: " not in text:
        raise Failed(text or "no results")  # Exa says in words that it found nothing.
    results = re.split(r"\n+---\n+(?=Title: )", text)
    return BETWEEN_RESULTS.join(cut(result, args) for result in results[: args.n])


def parallel(args):
    if args.fetch:
        tool, field, arguments = "web_fetch", "full_content", {"urls": [args.fetch], "full_content": True}
    else:
        tool, field = "web_search", "excerpts"
        arguments = {"objective": args.objective or args.query, "search_queries": [args.query]}
    arguments["session_id"] = session("parallel")
    return render(call("parallel", "https://search.parallel.ai/mcp", tool, arguments), field, args)


def tavily(args):
    if args.fetch:
        tool, field, arguments = "tavily_extract", "raw_content", {"urls": [args.fetch], "format": "markdown"}
    else:
        tool, field = "tavily_search", "content"
        arguments = {"query": args.query, "max_results": args.n, "search_depth": "basic"}
    # Without a key or this header, Tavily asks for a sign-in.
    headers = {"X-Tavily-Access-Mode": "keyless"}
    return render(call("tavily", "https://mcp.tavily.com/mcp/", tool, arguments, headers), field, args)


def jina(args):
    """Jina Reader reads pages and searches nothing, so a search reads Yahoo's
    results page. DuckDuckGo answers Jina with a bot check."""
    query = urlencode({"p": args.query, "ei": "UTF-8", "fr": "fp-tts"})
    target = args.fetch or f"https://search.yahoo.com/search?{query}"
    headers = {} if args.fetch else {"X-Respond-With": "html"}
    # Quoted whole into the path: Jina takes a query string for its own options.
    _, text = request("jina", f"https://r.jina.ai/{quote(target, safe=':/')}", headers, timeout=30)
    if not args.fetch:
        return yahoo(text, args)
    head, _, body = text.partition("\nMarkdown Content:\n")
    missing = re.search(r"^Warning: Target URL returned error (.+)", head, re.M)
    if missing:
        raise Failed(f"the page answered {missing[1]}")
    head = re.sub(r"\n+", "\n", head.strip()).replace("\nURL Source:", "\nURL:", 1)
    return body.strip() and f"{head}\n\n{cut(body, args)}"


def yahoo(page, args):
    """The organic results of a Yahoo results page."""
    blocks = re.split(r'<div[^>]*\sclass="(?:[^"]*\s)?algo[\s"]', page)[1:]
    if not blocks and "did not find results" not in page:
        raise Failed("Yahoo sent no results page")
    results = []
    for block in blocks[: args.n]:
        link = re.search(r'<a\s[^>]*?\bhref="([^"]+)"', block)
        title = re.search(r"<h3\b.*?</h3>", block, re.S)
        snippet = re.search(r'<div[^>]*\sclass="compText\b.*?</div>', block, re.S)
        if link and title:
            href = html.unescape(link[1])
            redirect = re.search(r"/RU=([^/]+)/", href)
            result = heading(words(title[0]), unquote(redirect[1]) if redirect else href)
            results.append(f"{result}\n\n{words(snippet[0])}" if snippet else result)
    return BETWEEN_RESULTS.join(results)


def words(markup):
    return " ".join(html.unescape(re.sub(r"<[^>]*>", "", markup)).split())


PROVIDERS = {"keenable": keenable, "exa": exa, "parallel": parallel, "tavily": tavily, "jina": jina}


def public(url):
    """Whether `url` names a page on the public web, with no password in it."""
    try:
        parts = urlsplit(url)
        host = (parts.hostname or "").rstrip(".")
    except ValueError:
        return False
    if parts.scheme not in ("http", "https") or "@" in parts.netloc:
        return False
    try:
        return ip_address(host).is_global
    except ValueError:
        # A name, else another spelling of an IP: `127.1` is 127.0.0.1.
        site, _, top = host.rpartition(".")
        return bool(site) and top[:1].isalpha() and top not in PRIVATE


def printable(text):
    """`text` without what a terminal would act on, such as a page's escape codes."""
    return re.sub(r"[\x00-\x08\x0b-\x1f\x7f-\x9f]", "", text)


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Search the public web, or read one public page.",
        epilog=f"Providers, in the order they are asked: {', '.join(PROVIDERS)}. "
        "Each takes an optional key from its own variable, such as KEENABLE_API_KEY.",
    )
    target = parser.add_mutually_exclusive_group(required=True)
    target.add_argument("query", nargs="?", help="what to search for, in quotes")
    target.add_argument("--fetch", metavar="URL", help="read this page instead of searching")
    parser.add_argument("--provider", choices=PROVIDERS, help="ask only this one")
    parser.add_argument("-n", type=int, default=3, metavar="N", help="search results, 1 to 10 (default: 3)")
    parser.add_argument("--objective", metavar="TEXT", help="for a search: what a useful result should say")
    parser.add_argument(
        "--max-chars",
        type=int,
        metavar="N",
        help="most text of a page (default: 4000) or a search result (default: 1200)",
    )
    args = parser.parse_args(argv)
    if args.fetch is not None and not public(args.fetch):
        parser.error("--fetch needs a public http(s) URL without credentials")
    if args.query is not None and not args.query.strip():
        parser.error("the query is empty")
    if not 1 <= args.n <= 10:
        parser.error("-n must be 1 to 10")
    if args.max_chars is None:
        args.max_chars = 4000 if args.fetch else 1200
    if args.max_chars < 1:
        parser.error("--max-chars must be positive")

    for provider in [args.provider] if args.provider else PROVIDERS:
        try:
            answer = PROVIDERS[provider](args)
            reason = "no text" if args.fetch else "no results"
        except Failed as error:
            answer, reason = "", str(error)
        except Exception as error:  # A provider that changed its answers must not stop the others.
            # Only the kind: the message can quote what was sent, a key included.
            answer, reason = "", f"unreadable answer ({type(error).__name__})"
        if answer:
            print(printable(answer))
            return 0
        if secret := key(provider):
            reason = reason.replace(secret, "[key]")
        # Without the addresses: a long one fills the line and hides the reason.
        reason = re.sub(r"https?://\S+", "…", reason)
        print(f"{provider}: {shorten(printable(reason), 200, placeholder='…')}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    for stream in (sys.stdout, sys.stderr):
        # Windows gives a pipe its legacy code page, which most pages don't fit.
        stream.reconfigure(encoding="utf-8", errors="replace")
    raise SystemExit(main())
