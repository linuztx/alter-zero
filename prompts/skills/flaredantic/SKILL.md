---
name: flaredantic
description: Give a local service a public URL with Flaredantic tunnels through Cloudflare, Serveo or Microsoft. Use when sharing localhost, publishing a dev server, getting a public HTTPS URL, testing webhooks, or forwarding TCP.
---

`flare` gives a running local service a public address. It is a tunnel, not hosting: the address works only while the app, this machine and `flare` keep running, and usually changes on the next start.

1. **Check what becomes public.** Make sure the port is the app the user means, and that it answers:

   ```sh
   curl -sS -o /dev/null -w '%{http_code}\n' 'http://localhost:8080/'
   ```

   Anyone with the address can reach the app, and HTTPS at the public endpoint does not supply application authentication. Ask first when it has a debug console, admin pages, a file listing or private data, and before sharing a database or SSH.

2. **Start it in the background** (`wait: 0`), and read the address from its output. Never guess one.

   ```sh
   flare --port 8080 --tunnel cloudflare --timeout 60 --verbose
   ```

   Cloudflare suits web apps and webhooks, and `--tunnel serveo` is the alternative. `--tcp` forwards raw TCP, always through Serveo, to a `host:port`. Use `--tunnel microsoft` only when the user asks for it, and read `reference.md` first: it can publish other ports as well. On Windows the command can't stay running, so use the Python API in `reference.md`.

3. **Test the public address** with the same request, and compare the answer with the local one: a provider's own page is not the app. A new address can take a few seconds. If you can't reach it from here, say it is untested.

4. **Report** the address, that it stays public until stopped, and how to stop it. Leave it running.

To stop it, press Ctrl+C in that shell or kill the shell. A `kill` of `flare` alone leaves the tunnel up, so check that the program it started (`cloudflared`, `ssh` or `devtunnel`) is gone too. Never `pkill` by name: another tunnel may be running.

If `flare` is missing, `pipx install flaredantic` installs it. The first start downloads the provider's program.

Share the app as it is: don't serve a folder to have something to share, bind the app to `0.0.0.0`, open firewall ports, or turn off authentication or TLS checks. Do not start a public tunnel as a documentation test.

`reference.md` in this skill's directory covers the Python API, each provider and what to do when a tunnel fails.
