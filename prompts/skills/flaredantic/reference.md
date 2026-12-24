# Flaredantic reference

Checked against Flaredantic 0.1.5 (https://github.com/linuztx/flaredantic). For
another version, trust `flare --help`.

## Options

`flare` takes `-p/--port`, `-t/--timeout`, `-v/--verbose`,
`--tunnel {cloudflare,serveo,microsoft}` and `--tcp`, and nothing else: it has
no option for a host, a custom domain, authentication, a protocol, a daemon or
a tunnel ID. `--timeout` covers only the wait for the address, not a download
or a login.

On Windows the command prints the address, then fails and closes the tunnel: it
waits on `signal.pause()`, which Windows lacks. Use the Python API there.

## Providers

| Provider | What `flare` runs | What to know |
| --- | --- | --- |
| Cloudflare | `cloudflared tunnel --protocol quic --url http://localhost:PORT` | The address is `https://….trycloudflare.com`, never `api.trycloudflare.com`. Where the network blocks QUIC, it is printed but doesn't answer, and no option changes the protocol. |
| Serveo | `ssh -R 80:localhost:PORT serveo.net`, or `-R 0:…` with `--tcp` | Needs an SSH client. A TCP address is `serveousercontent.com:PORT`, and its port is not the local one. |
| Microsoft | `devtunnel host flaredantic --allow-anonymous` | See below. |

`cloudflared` and `devtunnel` are downloaded once, into `~/.flaredantic`, and
not updated after that. Serveo's host key is kept in
`~/.flaredantic/ssh/known_hosts`: if it changes, tell the user rather than
deleting it.

### Microsoft

- The user signs in to GitHub with a code `flare` prints. That login is theirs,
  not the visitors': `--allow-anonymous` lets anyone in.
- The tunnel ID is always `flaredantic`, and every port that tunnel already has
  is published with yours. List them first with
  `~/.flaredantic/devtunnel port list flaredantic`. When there are others, use the
  Python API with a new `tunnel_id`.
- Stopping `flare` leaves the tunnel and its ports in the user's account. Delete
  them only when asked.

## Python

Install Flaredantic in the app's own environment. The address works while the
context is open:

```python
import signal
import sys
import time

from flaredantic import FlareConfig, FlareTunnel

signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))  # a kill closes the tunnel too

with FlareTunnel(FlareConfig(port=8080, timeout=60)) as tunnel:
    print(tunnel.tunnel_url, flush=True)
    while True:
        time.sleep(3600)
```

`ServeoTunnel(ServeoConfig(port=2222, tcp=True))` and
`MicrosoftTunnel(MicrosoftConfig(port=8080, tunnel_id="my-app"))`, from the same
package, work the same way. Every config also takes `bin_dir`, `timeout` (30)
and `verbose`. Keep the `signal` line: a program killed without it leaves the
tunnel up. Without a context, call `start()` and then `stop()`, and make a new
object to start again. The async context manager blocks the event loop while it
starts.

## When it fails

- **Refused, or a gateway error:** check that the app answers at
  `http://localhost:PORT`, where every provider forwards to.
- **No address in time:** raise `--timeout`, and look in the output for a
  download, a login or an SSH error.
- **An address that doesn't answer:** give it a few seconds, then check that
  `flare` and its child are still running, and try another provider.
- **It worked and then stopped:** `flare` doesn't say when the tunnel drops, as it
  stops reading its program's output once it has the address. Request the address
  again to know, and start a new tunnel.
- **Serveo is down:** offer Cloudflare for HTTP. Nothing here replaces it for TCP.
- **A permanent address, a custom domain or a login for visitors:** a quick
  tunnel has none of them. Say so.
