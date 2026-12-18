# Contributing to Sameframe

Thanks for your interest. Bug reports, fixes, documentation and well-scoped features are
all welcome.

## Before you start

- **Bugs**: open an issue with the bug template. Include the version (`/api/health`
  shows it), how you run Sameframe (Docker / bare metal, reverse proxy) and browser.
- **Features**: open an issue first so we can agree on the scope. Check the
  [non-goals](docs/ARCHITECTURE.md#1-goals-and-non-goals) — screen sharing, voice chat
  and re-streaming third-party video are deliberately out of scope for v1.
- **Security problems**: never in public issues, see [SECURITY.md](SECURITY.md).

## Development setup

The short version (details in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)):

```sh
make dev        # server on :8080 + web dev server on :5173; Ctrl-C stops both
```

Then open <http://localhost:5173> and sign in as `admin` / `sameframe-dev`.

## The rules that matter

1. **The protocol is the contract.** `server/` and `web/` never import from each other.
   Any change to a REST endpoint, a WebSocket message or a shared type starts with a
   change to [docs/PROTOCOL.md](docs/PROTOCOL.md) in the same pull request.
2. **Architecture and UI specs** live in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and
   [docs/DESIGN.md](docs/DESIGN.md). If your change departs from them, update them.
3. **Performance rules are requirements** (ARCHITECTURE §11): nothing on the playback hot
   path touches the database or disk; no new dependency in the initial web bundle without
   a reason.
4. **Tests**: new server behaviour gets a unit test (the room state machine is pure and
   easy to test) or an integration test in `server/tests/`; web logic gets a vitest test.
5. **Everything green** before you ask for review:

   ```sh
   make lint     # rustfmt, clippy -D warnings, prettier, eslint, svelte-check
   make test     # cargo test + vitest
   ```

## Pull requests

- One topic per pull request; keep unrelated refactors out.
- Describe *what* and *why*; link the issue.
- Screenshots (phone and desktop) for UI changes.
- Commit messages: imperative mood, a short subject line (`fix(server): …`,
  `feat(web): …` prefixes are welcome but not required).

By contributing you agree that your contribution is licensed under the
[MIT License](LICENSE).
