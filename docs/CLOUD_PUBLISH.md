# Cloud publish pipeline — design

> Implemented in `ci/publish.go` (functions `publish-server`, `publish-client`, `publish`, `verify-dns`). Differences from the first draft below: the CLI is v2.18.0 (`login --token` and the `maincloud` alias confirmed), the functions are uncached, `verify-dns` also takes the Cloudflare account ID, `--break-clients` was added, and the custom hostname is `tabletap.asoc.pro` (attached with `wrangler deploy --domain`).

Date: 2026-12-15. Status: approved by the user in conversation.

## Intent

Publish TableTap to the cloud with a single `dagger call`: the SpacetimeDB
module to Maincloud, the static Vite client to Cloudflare Workers. The user is
in development with no critical data now, but the database will eventually hold
data they must not lose, so the default behaviour must never wipe it.

## Goals

- `publish-server`, `publish-client` and `publish` functions in the existing
  `ci/` Dagger module, runnable locally.
- Secrets are Dagger secrets, never written to the repo or image layers.
- Server publish never deletes data unless explicitly asked.
- Local dev (`dagger call dev`, same-host `:3000` default) keeps working.

## Non-goals

- GitHub Actions / CI triggers (follow-up, after the data-persistence work).
- Backup/export/migration tooling (data-persistence phase).
- Staging environments, custom domains.

## Anti-goals

- A deploy that can silently wipe production data.
- Tokens baked into images, logs or committed files.
- Game traffic proxied through the Worker (client connects to Maincloud directly).

## Constraints

- Server is a Rust WASM SpacetimeDB module (`server/`); the CLI version used for
  publishing should match `spacetimeVersion` in `ci/main.go` (currently v2.18.0)
  and be compatible with Maincloud.
- Client is a static Vite build; it connects to SpacetimeDB over WebSocket.
- Maincloud database names are global; the name must be a parameter.
- Existing builds must run through Dagger (project CLAUDE.md).

## Approaches considered

1. **Dagger functions in the existing module (chosen).** Reuses pinned
   toolchains and `build-server`/`build-client`; the same code can later be
   called from GitHub Actions.
2. Shell script / Makefile on the host. Rejected: host toolchains aren't
   guaranteed (CLAUDE.md), and it wouldn't carry over to CI.
3. GitHub Actions only. Rejected for now by the user.

Cloudflare Workers static assets was chosen over Pages (Pages users are being
steered to Workers) — the user proposed Workers.

## Design

### `publish-server`
- Builds WASM via `BuildServer`.
- Container with the pinned `spacetimedb-cli`, runs
  `spacetime publish --bin-path … --server maincloud <db-name>`.
- Args: `--token` (Secret), `--db-name` (string), `--reset-data` (bool, default
  false).
- Default publishes in place; an incompatible schema change fails the publish
  and wipes nothing.
- `--reset-data` is the only path to `--delete-data`, and it requires an
  explicit confirmation in the call (the module passes `--delete-data` only
  when set; the user is expected to type it deliberately).

### `publish-client`
- `client/src/main.ts` `defaultServerUri()`: precedence stays `?server=` >
  saved localStorage > build-time `import.meta.env.VITE_DEFAULT_SERVER` >
  same-host `:3000`.
- `BuildClient` gains an optional `--server-uri` that is passed to the build as
  `VITE_DEFAULT_SERVER`. Without it the build is unchanged (dev).
- A `client/wrangler.jsonc` defines the worker name and static assets
  directory (`dist`).
- Runs `wrangler deploy` in a Node/bun container with
  `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` as Secrets.

### `publish`
- Runs server then client; client isn't deployed if the server publish fails.
- Defaults the client's server URI to Maincloud (`wss://maincloud.spacetimedb.com`).

## Open items for the builder

- **Verify** how the SpacetimeDB CLI accepts a token non-interactively in a
  container (env var vs writing its config file) from the docs before wiring.
  Adapt the secret handling accordingly; the Secret-argument interface stays.
- Confirm the exact Maincloud server alias/URL for the pinned CLI version.
- Choose the worker name and default db name (user may need a unique db name).
- Document first-run setup in CLAUDE.md: Cloudflare API token (Workers edit),
  account ID, SpacetimeDB login token.
- Decide whether to bump `spacetimedb` in `server/Cargo.toml` to line up with
  the CLI version (currently `"1.0.0"`, resolves to ≥1.12).
