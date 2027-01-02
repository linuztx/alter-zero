"""What stands in for the network while scripts/text_layout.sh looks at a
session (docs/performance/text-layout.md): the provider, the telemetry
collector, the release page and three MCP servers, over HTTPS on the loopback.

    stub.py WORK PROJECT    serve them, with the certificates in WORK/tls, on
                            the port that WORK/port then holds. WORK/release
                            is the newest version there is, WORK/news how much
                            the Alter Zero team has said, WORK/pace the
                            seconds between a model's words, and PROJECT where
                            the sessions are, for the model to work in
    stub.py stdio           a fourth MCP server, for a session to start itself
"""
import json
import os
import re
import ssl
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

# ---- The provider ----

# A record the listing's readers learn everything from, so nothing is left for
# a startup probe to ask: the window, that it sees images, how far it thinks.
MODELS = {
    "data": [
        {
            "id": "layout-model",
            "context_length": 200000,
            "architecture": {"input_modalities": ["text", "image"]},
            "supported_parameters": ["tools", "reasoning"],
            "reasoning": {"supported_efforts": ["high", "medium", "low"], "default_effort": "medium"},
        }
    ]
}
# Long enough, at the pace it is sent, for the status line to say so.
THOUGHT = "What is here? I'll look first, then write the file and run it. " * 8
ANSWER = """## What I did

I read `AGENTS.md`, wrote **hello.py** and changed *one* line of it:

1. It prints a [greeting](https://example.com/greeting).
2. It takes a name.

- Nothing else moved.
- > No test covers it yet.

```python
def hello(name: str = "you") -> None:
    print(f"Hello, {name}!")  # one line
```

| file | lines |
| --- | ---: |
| hello.py | 5 |

Stub work done.
"""


def jobs(project):
    """What the model does about each message that asks for work: its calls, a
    list for each time it is asked what comes next."""
    path = f"{project}/hello.py"
    before, after = '    print("Hi")\n', '    print("Hello")\n'
    # Not a command that only reads, which runs unreviewed.
    run = "python3 -I hello.py; for i in 1 2 3 4 5 6 7 8; do sleep 0.1; echo step $i; done"
    # Ends when the script says so.
    wait = "until [ -e go ]; do sleep 0.1; done"
    question = {
        "question": "Which greeting should it print?",
        "header": "Greeting",
        "options": [
            {"label": "Hello", "description": "The plain one"},
            {"label": "Hi", "description": "The short one"},
        ],
        "multiSelect": False,
    }
    return {
        "some work": [
            [
                ("read", {"file_path": f"{project}/AGENTS.md"}),
                ("bash", {"command": "ls -la", "description": "List the files"}),
            ],
            [("write", {"file_path": path, "content": f"def hello():\n{before}\n\nhello()\n"})],
            [("read", {"file_path": path})],
            [("edit", {"file_path": path, "old_string": before, "new_string": after})],
            [("bash", {"command": run, "description": "Run it"})],
        ],
        "a long job": [[("bash", {"command": wait, "description": "Wait for it"})]],
        "all your tools": [
            [
                ("taskcreate", {"subject": "Look around", "description": "Find where it greets"}),
                ("taskcreate", {"subject": "Ask", "description": "Which greeting it should be"}),
            ],
            [("taskupdate", {"taskId": "1", "status": "in_progress"}), ("skill", {"name": "alter-zero"})],
            [("agent", {"description": "Look around", "prompt": "Say hello.", "subagent_type": "general-purpose"})],
            [
                ("bash", {"command": "grep -rn hello .", "description": "Search"}),
                ("bash", {"command": "git status", "description": "See what changed"}),
                ("read", {"file_path": path}),
            ],
            [("taskupdate", {"taskId": "1", "status": "completed"}), ("askuserquestion", {"questions": [question]})],
            [("taskupdate", {"taskId": "2", "status": "completed"})],
            [("bash", {"command": wait, "wait": 1, "description": "A server"})],
        ],
        "ask a server": [
            [("toolsearch", {"query": "select:mcp__remote__tool_01,mcp__local__tool_02"})],
            [("mcp__remote__tool_01", {"owner": "layout", "repo": "hello"})],
            [("mcp__local__tool_02", {"repo": "hello"})],
        ],
    }


# What a session asks for beside its conversation, without tools, each told by
# the answer its prompt wants: auto mode's review of a command, the title, the
# message its user is likely to send next, and a recap for one who was away.
ASIDES = [
    {"verdict": "allow"},
    {"title": "Greet from hello.py"},
    {"suggestion": "run the tests"},
    {"summary": "You asked for a greeting. hello.py prints one.", "next_action": "Run the tests."},
]


def reply(asked, project):
    """What the model says next in the conversation `asked` carries, in blocks:
    a kind and its words, and for a call its id and its tool as well."""
    said = json.dumps(asked)
    greeting = [("text", f"Stub reply {said.count('Stub reply') + 1}.")]
    if not asked.get("tools"):
        fits = (answer for answer in ASIDES if all(f'\\"{key}\\"' in said for key in answer))
        return next(([("text", json.dumps(answer))] for answer in fits), greeting)
    able = jobs(project)
    wanted = [calls for job in re.findall("|".join(able), said) for calls in able[job]]
    # The calls made so far come along, each with its round in its id.
    done = len(set(re.findall(r"call_(\d+)_", said)))
    if done < len(wanted):
        thought = [] if done else [("thinking", THOUGHT)]
        calls = [("call", json.dumps(takes), f"call_{done}_{at}", tool) for at, (tool, takes) in enumerate(wanted[done])]
        return [*thought, ("text", "On it."), *calls]
    if wanted and "Stub work done" not in said:
        return [("text", ANSWER)]
    return greeting


def pieces(text):
    """Text as a model sends it, a few characters at a time."""
    return (text[at : at + 24] for at in range(0, len(text), 24))


# What closes a reply in Chat Completions, bare.
DONE = "[DONE]"


def chat(blocks):
    """The reply in Chat Completions: every event adds to one message."""

    def adds(**fields):
        return {"choices": [{"index": 0, "delta": fields}]}

    calls = 0
    for kind, words, *call in blocks:
        if call:
            named = {"id": call[0], "type": "function", "function": {"name": call[1], "arguments": ""}}
            yield adds(tool_calls=[{"index": calls, **named}])
        for piece in pieces(words):
            if call:
                yield adds(tool_calls=[{"index": calls, "function": {"arguments": piece}}])
            else:
                yield adds(**{{"thinking": "reasoning_content", "text": "content"}[kind]: piece})
        calls += bool(call)
    reason = "tool_calls" if calls else "stop"
    usage = {
        "prompt_tokens": 9000,
        "completion_tokens": 120,
        "total_tokens": 9120,
        "prompt_tokens_details": {"cached_tokens": 8000},
    }
    yield {"choices": [{"index": 0, "delta": {}, "finish_reason": reason}], "usage": usage}
    yield DONE


def anthropic(blocks):
    """The reply in Anthropic's Messages: a block is opened, added to, closed."""
    usage = {"input_tokens": 1000, "cache_read_input_tokens": 8000, "output_tokens": 1}
    message = {"id": "msg_layout", "type": "message", "role": "assistant", "content": []}
    yield {"type": "message_start", "message": {**message, "usage": usage}}
    reason = "end_turn"
    for index, (kind, words, *call) in enumerate(blocks):
        opened, adds, field = {
            "thinking": ({"thinking": "", "signature": ""}, "thinking_delta", "thinking"),
            "text": ({"text": ""}, "text_delta", "text"),
            "call": ({"input": {}}, "input_json_delta", "partial_json"),
        }[kind]
        if call:
            reason = kind = "tool_use"
            opened = {"id": call[0], "name": call[1], **opened}
        yield {"type": "content_block_start", "index": index, "content_block": {"type": kind, **opened}}
        for piece in pieces(words):
            yield {"type": "content_block_delta", "index": index, "delta": {"type": adds, field: piece}}
        if kind == "thinking":
            signed = {"type": "signature_delta", "signature": "bGF5b3V0"}
            yield {"type": "content_block_delta", "index": index, "delta": signed}
        yield {"type": "content_block_stop", "index": index}
    yield {"type": "message_delta", "delta": {"stop_reason": reason}, "usage": {"output_tokens": 120}}
    yield {"type": "message_stop"}


def responses(blocks):
    """The reply in OpenAI's Responses: an item is opened, added to, and said
    again whole."""
    yield {"type": "response.created", "response": {"id": "resp_layout", "status": "in_progress"}}
    for index, (kind, words, *call) in enumerate(blocks):
        item, adds, whole = {
            "thinking": (
                {"type": "reasoning", "summary": []},
                "reasoning_summary_text",
                {"summary": [{"type": "summary_text", "text": words}], "encrypted_content": "bGF5b3V0"},
            ),
            "text": (
                {"type": "message", "role": "assistant", "content": []},
                "output_text",
                {"content": [{"type": "output_text", "text": words, "annotations": []}]},
            ),
            "call": ({"type": "function_call", "arguments": ""}, "function_call_arguments", {"arguments": words}),
        }[kind]
        item["id"] = f"item_{index}"
        if call:
            item["call_id"], item["name"] = call
        yield {"type": "response.output_item.added", "output_index": index, "item": item}
        for piece in pieces(words):
            about = {"output_index": index, "item_id": item["id"]}
            yield {"type": f"response.{adds}.delta", **about, "delta": piece}
        yield {"type": "response.output_item.done", "output_index": index, "item": {**item, **whole}}
    usage = {
        "input_tokens": 9000,
        "input_tokens_details": {"cached_tokens": 8000},
        "output_tokens": 120,
        "output_tokens_details": {"reasoning_tokens": 40},
        "total_tokens": 9120,
    }
    response = {"id": "resp_layout", "status": "completed", "usage": usage}
    yield {"type": "response.completed", "response": response}


# Where each format is asked.
FORMATS = {"/v1/chat/completions": chat, "/v1/messages": anthropic, "/v1/responses": responses}


def events(said, pace):
    """The reply as a provider streams it, `pace` seconds between its words. It
    ends with the last of them: the app reads no further, and closes a
    connection that has more to say where it would keep one that hasn't."""
    for data in said:
        time.sleep(pace)
        named = f"event: {data['type']}\n" if "type" in data else ""
        yield f"{named}data: {data if data == DONE else json.dumps(data)}\n\n"


# ---- The MCP servers ----

# What a tool takes, as the TypeScript SDK writes it, as the Python one does,
# and as many do by hand.
SCHEMAS = [
    {
        "type": "object",
        "properties": {
            "owner": {"type": "string", "description": "Repository owner, an account or an organization"},
            "repo": {"type": "string", "description": "Repository name, without the .git suffix"},
            "query": {"type": "string", "description": "What to look for, in the search syntax of the site"},
            "page": {"type": "number", "description": "Page number for pagination (min 1)", "minimum": 1},
            "state": {"type": "string", "enum": ["open", "closed", "all"], "description": "Which state to filter by"},
            "labels": {"type": "array", "items": {"type": "string"}, "description": "Labels to filter by"},
        },
        "required": ["owner", "repo"],
        "additionalProperties": False,
        "$schema": "http://json-schema.org/draft-07/schema#",
    },
    {
        "properties": {
            "owner": {"description": "Repository owner, an account or an organization", "title": "Owner", "type": "string"},
            "repo": {"description": "Repository name, without the .git suffix", "title": "Repo", "type": "string"},
            "query": {"anyOf": [{"type": "string"}, {"type": "null"}], "default": None, "title": "Query"},
            "page": {"default": 1, "title": "Page", "type": "integer"},
        },
        "required": ["owner", "repo"],
        "title": "Arguments",
        "type": "object",
    },
    {
        "type": "object",
        "properties": {"repo": {"type": "string", "description": "Repository name"}},
        "required": ["repo"],
    },
]
TOOLS = [
    {
        "name": f"tool_{i:02}",
        "description": f"Does thing number {i} to a repository. Use it when the user asks about item {i}.",
        "inputSchema": SCHEMAS[i % len(SCHEMAS)],
        "annotations": {"readOnlyHint": True, "openWorldHint": True},
    }
    for i in range(30)
]
LISTS = {
    "tools/list": {"tools": TOOLS},
    "prompts/list": {
        "prompts": [
            {
                "name": "summary",
                "description": "Writes a summary",
                "arguments": [{"name": "topic", "required": True}],
            }
        ]
    },
    "resources/list": {
        "resources": [{"uri": "file:///docs/a.md", "name": "a.md", "mimeType": "text/markdown"}]
    },
    "resources/templates/list": {
        "resourceTemplates": [{"uriTemplate": "file:///docs/{name}", "name": "Docs"}]
    },
}
OFFERS = {kind: {"listChanged": True} for kind in ("tools", "prompts", "resources")}
INFO = {"name": "layout", "version": "1.0.0"}
ADVICE = "Look a repository up before you change anything in it."
TOKEN = "layout"


def answer(asked, modern):
    method = asked["method"]
    if method in LISTS:
        result = LISTS[method]
    elif method == "tools/call":
        result = {"content": [{"type": "text", "text": f"Did what {asked['params']['name']} does."}]}
    elif modern and method == "server/discover":
        result = {
            "supportedVersions": ["2026-07-28"],
            "capabilities": OFFERS,
            "instructions": ADVICE,
            "_meta": {"io.modelcontextprotocol/serverInfo": INFO},
        }
    elif not modern and method == "initialize":
        result = {
            "protocolVersion": asked["params"]["protocolVersion"],
            "capabilities": OFFERS,
            "instructions": ADVICE,
            "serverInfo": INFO,
        }
    else:
        error = {"code": -32601, "message": "Method not found"}
        return {"jsonrpc": "2.0", "id": asked["id"], "error": error}
    if modern:
        result = {"resultType": "complete", **result}
    return {"jsonrpc": "2.0", "id": asked["id"], "result": result}


def quiet():
    """The stream a server says its changes on: open, and nothing said."""
    while True:
        yield ": still here\n\n"
        time.sleep(15)


# ---- The collector ----

# What the Alter Zero team says, in the order it says it.
NEWS = [
    {
        "id": "layoutfirst1",
        "kind": "poll",
        "title": "What should we build next?",
        "body": "One of these comes first. Which would you use every day?",
        "options": ["Voice input", "Vim keys", "Shared sessions"],
        "other": True,
        "comment": True,
        "systems": ["linux", "macos", "windows"],
        "min_version": "0.1.0",
        "closes_on": "2099-12-31",
    },
    {
        "id": "layoutsecond",
        "kind": "note",
        "title": "Version 99 reads your mind",
        "body": "It also prints a greeting.",
        "link": "https://example.com/news",
    },
]

# The server a session starts itself, on its standard input and output.
if sys.argv[1] == "stdio":
    for line in sys.stdin:
        asked = json.loads(line)
        if "id" in asked:
            print(json.dumps(answer(asked, False)), flush=True)
    sys.exit()

# ---- What is reached over HTTPS ----

work, project = sys.argv[1:]


def told(name):
    """What the script has in this file of WORK by now."""
    with open(f"{work}/{name}") as file:
        return file.read().strip()


class Stub(BaseHTTPRequestHandler):
    """The provider is at /v1, in FORMATS. Three MCP servers: /mcp speaks today's
    protocol, /older the one before, in events, and /keyed the same in plain
    answers. All but /older want TOKEN, which /token hands out for a second at
    a time. The release page is asked with HEAD, the collector has its NEWS
    beside the ping, and any other POST is one."""

    protocol_version = "HTTP/1.1"
    MCP = ("/mcp", "/older", "/keyed")

    def do_HEAD(self):
        if self.path == "/releases/latest":
            self.reply(302, location=f"/releases/tag/v{told('release')}")
        else:
            self.reply(200)

    def do_GET(self):
        if self.path.startswith("/v1/models"):
            self.reply(200, MODELS)
        elif self.path == "/older":
            self.stream(quiet())
        elif self.path == "/announcements":
            self.reply(200, {"v": 1, "announcements": NEWS[int(told("news")) - 1 :: -1]})
        else:
            self.reply(405 if self.path in self.MCP else 404)

    def do_POST(self):
        sent = self.rfile.read(int(self.headers["content-length"]))
        speak = FORMATS.get(self.path.split("?")[0])
        if speak:
            self.stream(events(speak(reply(json.loads(sent), project)), float(told("pace"))))
        elif self.path == "/token":
            self.reply(200, {"access_token": TOKEN, "token_type": "Bearer", "expires_in": 1})
        elif self.path in self.MCP:
            self.mcp(json.loads(sent))
        else:
            self.reply(204)

    def mcp(self, asked):
        if self.path != "/older" and self.headers["authorization"] != f"Bearer {TOKEN}":
            self.reply(401)
        elif "id" not in asked:
            self.reply(202)
        elif asked["method"] == "subscriptions/listen":
            self.stream(quiet())
        elif self.path == "/older":
            # Servers don't come up together. This one is there after the rest,
            # so what the session made of theirs is made again.
            if asked["method"] == "initialize":
                time.sleep(40 * float(told("pace")))
            self.stream([f"event: message\ndata: {json.dumps(answer(asked, False))}\n\n"])
        else:
            self.reply(200, answer(asked, self.path == "/mcp"))

    def head(self, status, **headers):
        self.send_response(status)
        if self.path == "/older":
            headers["mcp_session_id"] = "layout"
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.end_headers()

    def reply(self, status, said=None, **headers):
        """An answer in one piece: JSON, or a status and its headers alone."""
        body = b"" if said is None else json.dumps(said).encode()
        if body:
            headers["content_type"] = "application/json"
        self.head(status, content_length=str(len(body)), **headers)
        self.wfile.write(body)

    def stream(self, said):
        """An answer in events, each a chunk of its own."""
        self.head(200, content_type="text/event-stream", transfer_encoding="chunked")
        for event in said:
            self.wfile.write(f"{len(event.encode()):x}\r\n{event}\r\n".encode())
        self.wfile.write(b"0\r\n\r\n")

    def log_message(self, *_args):
        pass


class Server(ThreadingHTTPServer):
    def finish_request(self, request, client_address):
        # The handshake belongs to the connection's own thread: where they are
        # accepted, a client slow over its own would hold up the rest.
        with context.wrap_socket(request, server_side=True) as secure:
            super().finish_request(secure, client_address)

    def handle_error(self, *_args):
        """All there is to say is that a session it was serving is gone."""


context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(f"{work}/tls/chain.pem", f"{work}/tls/server.key")
# It takes whatever port is free and says which, so no two stubs want one.
server = Server(("127.0.0.1", 0), Stub)
with open(f"{work}/port.new", "w") as port:
    port.write(str(server.server_port))
os.rename(f"{work}/port.new", f"{work}/port")
server.serve_forever()
