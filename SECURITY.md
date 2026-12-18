# Security policy

## Reporting a vulnerability

Please **do not** open a public issue for security problems.

Report them privately through GitHub: open the repository's **Security** tab and choose
**Report a vulnerability** (a private security advisory). Include:

- the affected version or commit,
- what an attacker can do and under which preconditions (signed in? which role?),
- steps or a proof of concept to reproduce it.

You will get an answer as soon as possible. Once a fix is released the advisory is
published with credit to the reporter, unless you prefer to stay anonymous.

## Supported versions

Only the latest release receives security fixes. Sameframe is self-hosted: keep your
container image up to date (see [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md#upgrading)).

## Scope

In scope: the server (`server/`), the web app (`web/`), the Docker image and the example
configurations in this repository.

Out of scope: vulnerabilities in yt-dlp, ffmpeg, deno or the base image themselves (report
them upstream; we will update the image), and problems that need an already compromised
admin account or host.

The design choices behind Sameframe's security (sessions, origin checks, CSP, process
spawning) are summarised in [docs/ARCHITECTURE.md §12](docs/ARCHITECTURE.md#12-security)
and the hardening checklist in [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md#security-checklist).
