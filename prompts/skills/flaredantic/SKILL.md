---
name: flaredantic
description: Exposes localhost to the internet. Gives a local web app, API, webhook endpoint or TCP port a public URL through Cloudflare, Microsoft Dev Tunnels, Tailscale Funnel, Pinggy, localhost.run, Serveo or bore, and closes the tunnel again. Use when something that runs on this machine has to be reachable from outside, for example to share a preview, receive webhooks or OAuth callbacks, or try an app on a phone, or when the user asks for a tunnel, a public link or an alternative to ngrok.
license: Apache-2.0
compatibility: Needs Python 3.9 or newer and internet access. The providers pinggy, localhost.run and serveo also need the ssh command.
---

# flaredantic

`flare start PORT` makes a local port public and prints its URL. The tunnel runs in the
background until `flare stop PORT`. No account is needed.

If `flare --version` fails, install it with `pip install -U flaredantic`. If the system's Python
doesn't allow that, use `uv tool install -U flaredantic` or `pipx install flaredantic`.

## Before opening a tunnel

Anyone who has the URL can reach the port. Open a tunnel only if the user asked for it or
agreed to it. If the service has no login of its own and holds private data or can change
something, e.g. a database, an admin page or a debugger, say so and let the user decide first.

## Steps

1. Start the local server, if it isn't running. It has to run for as long as the tunnel. Make sure
   that it isn't stopped together with your command or session, e.g. with
   `nohup python3 app.py > app.log 2>&1 &`. Check that it answers:

   ```bash
   curl -s -o /dev/null -w '%{http_code}\n' http://localhost:8080
   ```

   For a webhook, also try the kind of request that will come, e.g. with `-X POST`.

2. Open the tunnel. Set a time to live that fits the task, so that it can't be forgotten:

   ```bash
   flare start 8080 --ttl 2h
   ```

   This is right for most web servers. If the server streams events (SSE), as many MCP servers and
   chats do, the [provider](#providers) has to be another one. For anything but a web server, see
   [below](#what-the-local-port-speaks).

   The command goes to the background by itself, without `&` or `nohup`, and returns as soon as
   the URL works. It takes some seconds, or longer the first time because of a download. stdout is
   the URL and nothing else. stderr says in how much time the tunnel ends, and has warnings if
   there are any.

3. Check the URL like the local server. If this machine can't open public URLs, tell the user that
   you couldn't check it.

4. Give the user the URL. Say when it ends, and that this computer has to stay on until then.

5. When it is no longer needed, close it. If you have started the server for this, stop that too:

   ```bash
   flare stop 8080
   ```

To look up the URL later, use `flare list`.

## A URL that stays the same

Most providers give every tunnel a new URL. If it will be registered somewhere, e.g. for webhooks,
use a persistent one. These two give the same URL again after a stop, and have no timeout. They
need an account, so ask the user which one to use:

- GitHub account: `flare start 8080 --provider microsoft`. Every port has its own URL, so stay with
  the same port. Microsoft deletes a tunnel after 30 days without use, then the URL can change.
  A second one at the same time needs its own ID, or it cuts off the first one:
  `flare start 3000 --provider microsoft -o tunnel_id=NAME`
- Tailscale account: `flare start 8080 --provider tailscale`. The URL belongs to this computer, so
  only one tunnel can be open at a time.

Leave out `--ttl` if the URL is meant to stay in use, and tell the user that it only works while
this computer, the server and the tunnel are running. After a restart of the computer, start the
server and the tunnel again.

The first time, and again when a login has expired, the user has to open links. There can be more
than one: `tailscale` asks to log in, and then to enable Funnel. For each of them, the command
prints the link, exits with 4, and waits in the background for up to 15 minutes. There is no public
URL yet. Go on like this until there is one:

1. Give the user the whole link, and the code to enter there if the output has one. Say what it is
   for, and ask them to tell you when they are done. It is their account, so don't log in for them.
2. When they say so, run the same command again. It prints the public URL and exits with 0, or it
   prints the next link and exits with 4. "Still to do" means that the last one isn't done yet.

Coming back too late is no problem, the command prints a new link then.

A login expires after several days with `microsoft`, and after 180 days with `tailscale`, unless the
user turns off key expiry for this machine at https://login.tailscale.com/admin/machines. That can
be the reason if the URL stops working while `flare status 8080` still says `running`. Stop the
tunnel and start it again then: there may be a new link to log in, and the URL stays the same.

## What the local port speaks

| Local service | Command | Output |
|---|---|---|
| Web server | `flare start 8080` | `https://...` |
| Web server with HTTPS, a self-signed certificate is fine | `flare start 8443 --protocol https` | `https://...` |
| Any other TCP service, e.g. SSH or a database | `flare start 5432 --protocol tcp` | `host:port` |
| Server that has to receive the encrypted traffic itself | `flare start 8443 --protocol tls` | `host:port` |

With `tcp`, the service is public just as it is: the tunnel adds neither a login nor encryption for
those who connect.

## Other commands

- `flare list` shows the running tunnels
- `flare status 8080` shows how one is doing, why it has ended, or that the local web server is gone
- `flare logs 8080` shows its log
- `flare stop --all` stops all of them, also those that the user or others have opened

A port stands for all its tunnels. To stop one of several, use its name from `flare list`.

With `--json`, a command prints one JSON object instead. For `flare start`:

```json
{"name": "cloudflare-8080", "status": "running", "url": "https://...", "port": 8080, "protocol": "http", "provider": "cloudflare", "started_at": "...", "expires_at": "...", "warnings": [], "action": null, "error": null, "reused": false}
```

If the user has to open a link, `status` is `action_required`, `action` has its `title`, the `url`
and maybe a `code`, and `hint` tells how to go on.

## Exit codes

| Code | Meaning | What to do |
|---|---|---|
| 0 | Done | Look at the warnings on stderr |
| 1 | Failed | stderr says why, and what else may work |
| 2 | Wrong usage | See `flare start --help` |
| 3 | There is no such tunnel | It has been stopped already, see `flare list` |
| 4 | The user has to open a link first | Give it to them, then run the same command again, see [above](#a-url-that-stays-the-same) |

## Providers

The default is right in most cases. Choose another one with `--provider`.

- **Persistent**: whether the URL is the same again after a stop, or a restart of this computer. If
  not, the next tunnel has a new one, so give that to the user.
- **Timeout**: when the provider closes the tunnel, even if `--ttl` is longer. Without one, it runs
  until it is stopped.

| Provider | Protocols | Persistent | Timeout | Good to know |
|---|---|---|---|---|
| `cloudflare` | http, https | No | None | Default for these. Holds back event streams (SSE) |
| `pinggy` | http, https, tcp, tls | No | 60 minutes | Default for tcp and tls. Browsers show a warning page first |
| `localhost.run` | http | No, the URL even changes while it runs | None | `flare list` has the current URL |
| `serveo` | http, tcp | No | 10 minutes, 30 with tcp | Browsers show a warning page first. tcp needs an account there |
| `microsoft` | http, https | Yes, unless unused for 30 days | None | Needs a login with GitHub. Browsers show a warning page on the first visit |
| `tailscale` | http, https | Yes | None | Needs a login, and Funnel enabled. The first time, the URL can take 10 minutes to work |
| `bore` | tcp | With `-o remote_port=PORT` | None | For a bore server of the user: `flare start 5432 --provider bore -o server=HOST` |

Event streams get through `pinggy`, best for up to an hour, and `localhost.run`, for longer.

## Problems

- **Visitors get errors, e.g. 502 or 530**: `flare status 8080` tells what is gone. If it is the local
  server, look at its log and restart only that, the tunnel keeps its URL. If it is the tunnel,
  start it again.
- **"Blocked request", "Invalid Host header" or 400 from the app**: it only accepts host names it
  knows. Allow the one of the tunnel: `server.allowedHosts` in Vite, `allowedDevOrigins` in Next.js,
  `ALLOWED_HOSTS` and `CSRF_TRUSTED_ORIGINS` in Django, `config.hosts` in Rails.
- **The name of the URL can't be resolved**: wait a minute before trying again. Every try before
  the name exists makes it take longer.
- **No connection to the provider**: a firewall or sandbox may block it. cloudflare needs port 7844,
  pinggy 443, serveo 22 or 443, localhost.run 22.
