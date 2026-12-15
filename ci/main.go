// Package main is the Dagger pipeline for TableTap: build, check and run the
// whole stack (SpacetimeDB + published module + client) with one command.
//
// Functions:
//
//	dev        – SpacetimeDB with the module published + the client web server
//	build-server – compile the Rust SpacetimeDB module to WASM
//	build-client – bundle the TypeScript/Vite client
//	check      – type-check the client (tsc --noEmit)
//	test       – run the server's unit tests (cargo test, host target)
//	bindings   – regenerate client/src/module_bindings from the server module
//	all        – check + test + build-client + build-server (what CI should run)
//
// Quick start (from the repository root; `make help` lists shortcuts):
//
//	dagger -m ci call dev up --ports 3000:3000 --ports 8080:8080
//	# open http://localhost:8080
//
// Builds are cached (cargo registry + target dir, bun install cache), so only
// the first run is slow.
package main

import (
	"context"
	"dagger/tabletap-ci/internal/dagger"
	"fmt"
)

// spacetimeVersion is the SpacetimeDB release (CLI + standalone server)
// downloaded into the containers. Keep in sync with the exact pins of the
// `spacetimedb` crate in server/Cargo.toml and the `spacetimedb` npm package in
// client/package.json.
const spacetimeVersion = "v2.18.0"

// rustImage is the toolchain used to build the module. spacetimedb 2.18
// requires rustc >= 1.97 (its rust-version).
const rustImage = "rust:1.100.1-bookworm"

// Ports the dev service listens on inside the container.
const (
	dbPort     = 3000
	clientPort = 8080
)

// TabletapCi is the root Dagger module object.
type TabletapCi struct{}

// ---------------------------------------------------------------------------
// Shared building blocks
// ---------------------------------------------------------------------------

// withSpacetime installs the spacetimedb-cli and spacetimedb-standalone
// binaries into the given container.
func withSpacetime(ctr *dagger.Container) *dagger.Container {
	url := fmt.Sprintf(
		"https://github.com/clockworklabs/SpacetimeDB/releases/download/%s/spacetime-x86_64-unknown-linux-gnu.tar.gz",
		spacetimeVersion,
	)
	return ctr.
		WithExec([]string{"sh", "-c", fmt.Sprintf(`curl -fsSL "%s" | tar -xz -C /usr/local/bin/`, url)}).
		WithExec([]string{"chmod", "+x", "/usr/local/bin/spacetimedb-cli", "/usr/local/bin/spacetimedb-standalone"})
}

// rustBase is a Rust toolchain with the wasm target and cargo caches mounted.
// The target dir lives in a cache volume (CARGO_TARGET_DIR) so incremental
// builds are fast; anything you need afterwards must be copied out of it.
//
// The cargo volumes are shared by every source tree that runs this pipeline
// (other checkouts, git worktrees), so they are mounted with
// CacheSharingModeLocked: one build at a time uses them. Without the lock,
// two concurrent builds race unpacking crates into the registry ("File
// exists") and one build can pick up the other's output. See also the touch
// in BuildServer.
func rustBase(src *dagger.Directory) *dagger.Container {
	locked := dagger.ContainerWithMountedCacheOpts{Sharing: dagger.CacheSharingModeLocked}
	return dag.Container().
		From(rustImage).
		WithMountedCache("/usr/local/cargo/registry", dag.CacheVolume("tabletap-cargo-registry"), locked).
		WithMountedCache("/usr/local/cargo/git", dag.CacheVolume("tabletap-cargo-git"), locked).
		WithMountedCache("/target", dag.CacheVolume("tabletap-cargo-target"), locked).
		WithEnvVariable("CARGO_TARGET_DIR", "/target").
		WithMountedDirectory("/src", src.Directory("server")).
		WithWorkdir("/src").
		WithExec([]string{"rustup", "target", "add", "wasm32-unknown-unknown"})
}

// spacetimeBase is a slim Debian image with the SpacetimeDB CLI and standalone
// server installed (used to publish, serve and generate bindings).
func spacetimeBase() *dagger.Container {
	return withSpacetime(
		dag.Container().
			From("debian:bookworm-slim").
			WithExec([]string{"apt-get", "update", "-qq"}).
			WithExec([]string{
				"apt-get", "install", "-y", "--no-install-recommends",
				"ca-certificates", "curl", "openssl", "python3",
			}).
			WithExec([]string{"apt-get", "clean"}),
	)
}

// clientBase has the client sources with dependencies installed. Dependencies
// are installed from package.json + bun.lock only, so editing source files
// does not invalidate the install layer.
func clientBase(src *dagger.Directory) *dagger.Container {
	return dag.Container().
		From("oven/bun:1").
		WithMountedCache("/root/.bun/install/cache", dag.CacheVolume("tabletap-bun-cache")).
		WithWorkdir("/app").
		WithFile("/app/package.json", src.File("client/package.json")).
		WithFile("/app/bun.lock", src.File("client/bun.lock")).
		WithExec([]string{"bun", "install"}).
		WithDirectory("/app", src.Directory("client"), dagger.ContainerWithDirectoryOpts{
			Exclude: []string{"node_modules", "dist"},
		})
}

// ---------------------------------------------------------------------------
// Build / check
// ---------------------------------------------------------------------------

// BuildServer compiles the Rust SpacetimeDB module to a WASM binary.
//
//	dagger -m ci call build-server export --path ./tabletap.wasm
func (m *TabletapCi) BuildServer(
	// Repository root.
	// +defaultPath="/"
	// +ignore=["**/node_modules", "**/target", "**/dist", ".git"]
	src *dagger.Directory,
) *dagger.File {
	// Cargo decides whether the tabletap crate is fresh by comparing source
	// mtimes with the last build in the shared target volume. A tree whose
	// sources are older than another tree's last build would silently reuse
	// that build's WASM. Touching the crate's own sources forces cargo to
	// recompile this crate from the source given here; dependencies keep
	// their (hash-keyed) cached artifacts, so this costs only the crate itself.
	return rustBase(src).
		WithExec([]string{"sh", "-c",
			"find /src -name '*.rs' -exec touch {} + && " +
				"cargo build --locked --target wasm32-unknown-unknown --release && " +
				"mkdir -p /out && cp /target/wasm32-unknown-unknown/release/tabletap.wasm /out/tabletap.wasm"}).
		File("/out/tabletap.wasm")
}

// BuildClient bundles the TypeScript/Vite client into a static dist directory.
//
//	dagger -m ci call build-client export --path ./dist
//	dagger -m ci call build-client --server-uri wss://maincloud.spacetimedb.com export --path ./dist
func (m *TabletapCi) BuildClient(
	// Repository root.
	// +defaultPath="/"
	// +ignore=["**/node_modules", "**/target", "**/dist", ".git"]
	src *dagger.Directory,
	// Default SpacetimeDB address baked into the bundle (e.g.
	// wss://maincloud.spacetimedb.com). Empty keeps the same-host default.
	// +optional
	serverUri string,
	// SpacetimeDB database name baked into the bundle (the name the module was
	// published under). Empty keeps the local-dev default, `tabletap`.
	// +optional
	databaseName string,
) *dagger.Directory {
	ctr := clientBase(src)
	if serverUri != "" {
		ctr = ctr.WithEnvVariable("VITE_DEFAULT_SERVER", serverUri)
	}
	if databaseName != "" {
		ctr = ctr.WithEnvVariable("VITE_DATABASE_NAME", databaseName)
	}
	return ctr.
		WithExec([]string{"bunx", "vite", "build"}).
		Directory("/app/dist")
}

// Check type-checks the client without emitting anything. Fails on type errors.
//
//	dagger -m ci call check
func (m *TabletapCi) Check(
	ctx context.Context,
	// Repository root.
	// +defaultPath="/"
	// +ignore=["**/node_modules", "**/target", "**/dist", ".git"]
	src *dagger.Directory,
) (string, error) {
	_, err := clientBase(src).
		WithExec([]string{"bunx", "tsc", "--noEmit"}).
		Sync(ctx)
	if err != nil {
		return "", err
	}
	return "client type-check passed", nil
}

// Test runs the server's unit tests (`cargo test --locked`, the rules library
// and anything else with #[cfg(test)]) on the host target, in the same image
// and cargo caches as build-server. Host artifacts live next to the wasm ones
// in the shared target volume (different target triple), so neither evicts
// the other.
//
//	dagger -m ci call test
func (m *TabletapCi) Test(
	ctx context.Context,
	// Repository root.
	// +defaultPath="/"
	// +ignore=["**/node_modules", "**/target", "**/dist", ".git"]
	src *dagger.Directory,
) (string, error) {
	// Same touch as BuildServer: always test the source given, not a stale build.
	return rustBase(src).
		WithExec([]string{"sh", "-c", "find /src -name '*.rs' -exec touch {} + && cargo test --locked 2>&1"}).
		Stdout(ctx)
}

// All type-checks the client, runs the server unit tests, and builds the client
// and the server. This is what a CI job should run.
//
//	dagger -m ci call all
func (m *TabletapCi) All(
	ctx context.Context,
	// Repository root.
	// +defaultPath="/"
	// +ignore=["**/node_modules", "**/target", "**/dist", ".git"]
	src *dagger.Directory,
) (string, error) {
	if _, err := m.Check(ctx, src); err != nil {
		return "", err
	}
	if _, err := m.Test(ctx, src); err != nil {
		return "", err
	}
	if _, err := m.BuildClient(src, "", "").Sync(ctx); err != nil {
		return "", err
	}
	if _, err := m.BuildServer(src).Sync(ctx); err != nil {
		return "", err
	}
	return "type-check, server tests, client build and server build all passed", nil
}

// Bindings regenerates the TypeScript bindings from the compiled server module
// (the same WASM that `build-server` produces). Export the result over the
// checked-in bindings, then review with `git diff`:
//
//	dagger -m ci call bindings export --path client/src/module_bindings --wipe
func (m *TabletapCi) Bindings(
	// Repository root.
	// +defaultPath="/"
	// +ignore=["**/node_modules", "**/target", "**/dist", ".git"]
	src *dagger.Directory,
) *dagger.Directory {
	return spacetimeBase().
		WithFile("/module.wasm", m.BuildServer(src)).
		WithExec([]string{
			"spacetimedb-cli", "generate",
			"--lang", "typescript",
			"--out-dir", "/out",
			"--bin-path", "/module.wasm",
			"--yes",
		}).
		Directory("/out")
}

// ---------------------------------------------------------------------------
// Dev environment
// ---------------------------------------------------------------------------

// Dev runs the whole stack in one container:
//   - SpacetimeDB on :3000 with the tabletap module already published
//   - the built client served on :8080
//
// Tunnel both ports to the host and open the browser:
//
//	dagger -m ci call dev up --ports 3000:3000 --ports 8080:8080
//
// If a host port is taken, change the left side (e.g. --ports 18080:8080) and
// pass ?server=localhost:<db port> to the page if you moved the database port.
func (m *TabletapCi) Dev(
	// Repository root.
	// +defaultPath="/"
	// +ignore=["**/node_modules", "**/target", "**/dist", ".git"]
	src *dagger.Directory,
	// Keep game data between runs (stored in a cache volume) instead of
	// starting from an empty in-memory database every time.
	// +optional
	persist bool,
) *dagger.Service {
	wasm := m.BuildServer(src)
	dist := m.BuildClient(src, "", "")

	storage := "--in-memory"
	publishData := "--delete-data=always"
	if persist {
		storage = ""
		// Only wipe the data if the new module schema conflicts with the old.
		publishData = "--delete-data=on-conflict"
	}

	startupScript := fmt.Sprintf(`#!/bin/sh
set -e

echo "[tabletap] generating JWT keys (PKCS#8 EC P-256)..."
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out /tmp/jwt_private.pem
openssl pkey -in /tmp/jwt_private.pem -pubout -out /tmp/jwt_public.pem

echo "[tabletap] starting SpacetimeDB (port %[1]d)..."
mkdir -p /data/stdb
/usr/local/bin/spacetimedb-standalone start \
    --listen-addr 0.0.0.0:%[1]d \
    --data-dir /data/stdb \
    %[3]s \
    --non-interactive \
    --jwt-priv-key-path /tmp/jwt_private.pem \
    --jwt-pub-key-path /tmp/jwt_public.pem &
STDB_PID=$!

echo "[tabletap] waiting for SpacetimeDB..."
attempts=0
until /usr/local/bin/spacetimedb-cli server ping http://localhost:%[1]d >/dev/null 2>&1; do
    attempts=$((attempts + 1))
    [ "$attempts" -lt 60 ] || { echo "[tabletap] ERROR: SpacetimeDB did not become ready"; exit 1; }
    sleep 1
done
echo "[tabletap] SpacetimeDB ready."

echo "[tabletap] publishing tabletap module..."
/usr/local/bin/spacetimedb-cli publish \
    --bin-path /module.wasm \
    --server http://localhost:%[1]d \
    %[4]s \
    --yes \
    tabletap
echo "[tabletap] module published."

echo "[tabletap] serving client on :%[2]d..."
python3 -m http.server %[2]d --directory /client &

printf '\n  SpacetimeDB  ws://localhost:%[1]d\n  Client UI    http://localhost:%[2]d\n\n'
wait $STDB_PID
`, dbPort, clientPort, storage, publishData)

	ctr := spacetimeBase()

	if persist {
		ctr = ctr.WithMountedCache("/data", dag.CacheVolume("tabletap-stdb-data"))
	}

	return ctr.
		WithFile("/module.wasm", wasm).
		WithDirectory("/client", dist).
		WithNewFile("/start.sh", startupScript, dagger.ContainerWithNewFileOpts{Permissions: 0o755}).
		WithExposedPort(dbPort).
		WithExposedPort(clientPort).
		WithEntrypoint([]string{"/start.sh"}).
		AsService(dagger.ContainerAsServiceOpts{UseEntrypoint: true})
}
