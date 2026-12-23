# Flaredantic reference

Checked against Flaredantic 0.1.5, https://github.com/linuztx/flaredantic. For a newer version, trust `flare --help`.

## Options

`-p/--port` (required), `-t/--timeout` (seconds to wait for an address, 30 by default), `-v/--verbose`, `--tunnel` (`cloudflare`, `serveo` or `microsoft`) and `--tcp`, which always uses Serveo. There is none for a host, a domain, a password, the protocol or a tunnel ID.

## Providers

| Provider | What it runs | What to know |
| --- | --- | --- |
| Cloudflare | `cloudflared tunnel --protocol quic --url http://localhost:PORT` | A random `https://….trycloudflare.com` address, HTTP only. `cloudflared` is downloaded to `~/.flaredantic` on first use and never updated |
| Serveo | `ssh -R 80:localhost:PORT serveo.net` | An `https://….serveousercontent.com` address. Needs an SSH client |
| Serveo, `--tcp` | `ssh -R 0:localhost:PORT serveo.net` | `serveousercontent.com:PORT`, the port picked by Serveo. TCP gets no TLS |
| Microsoft | `devtunnel host flaredantic --allow-anonymous` | The user signs in through GitHub's device login. Visitors never do |

**Microsoft** hosts every port its tunnel ID holds, and the command line always uses the ID `flaredantic`. List them first with `~/.flaredantic/devtunnel port list flaredantic`: if there are ports that shouldn't be public, use a new ID through the Python API. Stopping leaves the tunnel in the user's account. Delete it only when asked.

**Serveo** keeps its known hosts in `~/.flaredantic/ssh`. Never turn off host-key checking or remove a changed key without checking why it changed.

## Python

Install Flaredantic in the app's own environment and start the app first. The tunnel lives as long as the `with` block:

```python
import signal
import sys
import time

from flaredantic import FlareConfig, FlareTunnel

signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))  # a kill closes the tunnel too

with FlareTunnel(FlareConfig(port=8080, timeout=60)) as tunnel:
    print(tunnel.tunnel_url, flush=True)
    while True:
        time.sleep(1)
```

`ServeoTunnel(ServeoConfig(port=2222, tcp=True))` and `MicrosoftTunnel(MicrosoftConfig(port=8080, tunnel_id="a-new-id"))` work the same way. Without `with`, `start()` returns the address and `stop()` closes it. Make a new tunnel object to start again. The async form blocks the event loop while it starts.

## When it fails

- **Connection refused, or a gateway error:** the app isn't answering HTTP on `localhost:PORT`.
- **No address in time:** `--timeout` covers the wait for an address, not the first download or a Microsoft login.
- **Cloudflare's address doesn't answer:** the network may block QUIC, and `flare` has no option for another protocol. Offer Serveo.
- **Serveo is down:** offer Cloudflare for HTTP. Nothing here replaces it for TCP.
- **It stopped working later:** `flare` stops reading the provider's log once it has the address, so it reports nothing. Request the address again to know.
- **It exits on Windows as soon as the address is up:** `flare` waits with a call Windows doesn't have. Use the Python API.
- **A custom domain, a visitor login or permanent hosting:** `flare` can't do it. Say so.
