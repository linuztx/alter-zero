---
name: flaredantic
description: Expose local services to the internet with Flaredantic tunnels. Use when sharing localhost, publishing a dev server, creating a public HTTPS URL, testing webhooks, forwarding TCP, or requesting Cloudflare, Serveo, or Microsoft tunnels.
---

Give a local service a temporary public address with `flare`. It is a tunnel, not hosting: it works while this machine, the app and the tunnel are running, and a restart can change the address.

```sh
flare --port 8080 --tunnel cloudflare --timeout 60 --verbose  # HTTP and webhooks: the default
flare --port 8080 --tunnel serveo --timeout 60 --verbose      # HTTP through Serveo
flare --port 2222 --tcp --timeout 60 --verbose                # raw TCP, always through Serveo
```

If `flare` is missing, run `pipx install flaredantic`. Read `reference.md` beside this file before using `--tunnel microsoft`, for the Python API, or when a tunnel fails.

1. **Check what will be public.** Make sure the port is the app the user means and that it answers (`ss -ltnp`, then `curl -sS -o /dev/null -w '%{http_code}\n' http://localhost:8080/`). Anyone with the address can reach it: HTTPS at the public endpoint does not supply application authentication. Get the user's explicit yes before exposing an admin page, a debug console, a directory listing, a database, SSH or private data.
2. **Start it in the background** (`wait: 0`) and keep the session. Read the address from its output, never guess it.
3. **Request a safe path at that address** and compare it with the local answer. A printed address proves nothing yet, and a provider's own page is not the app. Allow a few tries while DNS settles. If you can't reach it from here, say it is unverified.
4. **Report** the address, provider, local port, what you checked and how to stop it. Leave it running.
5. **Stop it** with Ctrl+C in its session, then check that `flare` and its child are gone. Never `pkill` by name.

Don't open firewall ports, bind the app to `0.0.0.0`, turn off authentication or TLS checks, or serve a folder just to have something to share. Do not start a public tunnel as a documentation test: explaining or integrating Flaredantic is not a request to go public.
