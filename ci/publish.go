// Cloud publish: the SpacetimeDB module goes to Maincloud, the static client to
// Cloudflare Workers. Everything here has side effects outside the repo, so
// every function is uncached (+cache="never") and its exec carries a
// time-based CACHEBUSTER (secret values are not part of Dagger's cache key,
// so an identical repeat call would otherwise return a stale result).
//
// See CLAUDE.md ("Cloud publish") for the credentials these need.
package main

import (
	"context"
	"dagger/tabletap-ci/internal/dagger"
	"fmt"
	"time"
)

// Maincloud is the SpacetimeDB-hosted cloud; the client connects to it
// directly over WebSocket (the Worker never proxies game traffic).
const maincloudWsUri = "wss://maincloud.spacetimedb.com"

// workerName must match "name" in client/wrangler.jsonc.
const workerName = "tabletap"

// PublishServer builds the module and publishes it to SpacetimeDB Maincloud.
//
// Existing data is kept: the module is updated in place, and an incompatible
// schema change makes the publish fail instead of wiping anything. Only
// --reset-data passes --delete-data=always (development use). A change that
// would break connected clients also fails unless --break-clients is given.
//
// Auth: `spacetimedb-cli login --token` stores the token in the CLI config for
// the duration of the exec; the config is removed on exit. `maincloud` is the
// CLI's built-in server alias.
//
//	dagger -m ci call publish-server --token env:STDB_TOKEN --db-name my-db
// +cache="never"
func (m *TabletapCi) PublishServer(
	ctx context.Context,
	// Repository root.
	// +defaultPath="/"
	// +ignore=["**/node_modules", "**/target", "**/dist", ".git"]
	src *dagger.Directory,
	// SpacetimeDB login token.
	token *dagger.Secret,
	// Maincloud database name (globally unique; lowercase letters, digits, dashes).
	dbName string,
	// DANGER: destroy all existing data when publishing (development only).
	// +optional
	resetData bool,
	// Allow a schema change that breaks connected clients (never deletes data).
	// +optional
	breakClients bool,
) (string, error) {
	args := []string{
		"spacetimedb-cli", "publish",
		"--bin-path", "/module.wasm",
		"--server", "maincloud",
		"--yes",
	}
	if resetData {
		args = append(args, "--delete-data=always")
	}
	if breakClients {
		args = append(args, "--break-clients")
	}
	args = append(args, dbName)

	// No `exec`: the EXIT trap must run to remove the stored token.
	script := `set -e
trap 'rm -rf "$HOME/.config/spacetime"' EXIT
spacetimedb-cli login --token "$STDB_TOKEN" >/dev/null
"$@"`

	return spacetimeBase().
		WithFile("/module.wasm", m.BuildServer(src)).
		WithSecretVariable("STDB_TOKEN", token).
		WithEnvVariable("CACHEBUSTER", time.Now().String()).
		WithExec(append([]string{"sh", "-c", script, "sh"}, args...)).
		Stdout(ctx)
}

// PublishClient builds the client (with the SpacetimeDB address baked in) and
// deploys it to Cloudflare Workers as static assets using wrangler. With
// --hostname it also attaches that custom domain to the worker (Cloudflare
// creates the DNS record; the zone must be on the same account).
//
//	dagger -m ci call publish-client --cf-token env:CF_TOKEN --cf-account-id env:CF_ACCOUNT_ID --db-name my-db
// +cache="never"
func (m *TabletapCi) PublishClient(
	ctx context.Context,
	// Repository root.
	// +defaultPath="/"
	// +ignore=["**/node_modules", "**/target", "**/dist", ".git"]
	src *dagger.Directory,
	// Cloudflare API token (Workers edit).
	cfToken *dagger.Secret,
	// Cloudflare account ID.
	cfAccountId *dagger.Secret,
	// SpacetimeDB address the client connects to by default.
	// +default="wss://maincloud.spacetimedb.com"
	serverUri string,
	// Name the module was published under on Maincloud (see publish-server
	// --db-name). The client connects to this database.
	dbName string,
	// Custom domain to attach to the worker (e.g. tabletap.asoc.pro). Empty
	// deploys to workers.dev only.
	// +optional
	hostname string,
) (string, error) {
	deployArgs := []string{"npx", "--yes", "wrangler@4", "deploy"}
	if hostname != "" {
		deployArgs = append(deployArgs, "--domain", hostname)
	}
	return dag.Container().
		From("node:22-slim").
		WithDirectory("/app", src.Directory("client"), dagger.ContainerWithDirectoryOpts{
			Exclude: []string{"node_modules", "dist"},
		}).
		WithDirectory("/app/dist", m.BuildClient(src, serverUri, dbName)).
		WithWorkdir("/app").
		WithSecretVariable("CLOUDFLARE_API_TOKEN", cfToken).
		WithSecretVariable("CLOUDFLARE_ACCOUNT_ID", cfAccountId).
		WithEnvVariable("CACHEBUSTER", time.Now().String()).
		WithExec(deployArgs).
		Stdout(ctx)
}

// Publish publishes the server module, then the client. The client is only
// deployed if the server publish succeeded. With --hostname the custom domain
// is verified afterwards (see verify-dns).
//
//	dagger -m ci call publish --stdb-token env:STDB_TOKEN \
//	  --cf-token env:CF_TOKEN --cf-account-id env:CF_ACCOUNT_ID \
//	  --db-name my-db --hostname tabletap.asoc.pro
// +cache="never"
func (m *TabletapCi) Publish(
	ctx context.Context,
	// Repository root.
	// +defaultPath="/"
	// +ignore=["**/node_modules", "**/target", "**/dist", ".git"]
	src *dagger.Directory,
	// SpacetimeDB login token.
	stdbToken *dagger.Secret,
	// Cloudflare API token.
	cfToken *dagger.Secret,
	// Cloudflare account ID.
	cfAccountId *dagger.Secret,
	// Maincloud database name.
	dbName string,
	// DANGER: destroy all existing data when publishing (development only).
	// +optional
	resetData bool,
	// Allow a schema change that breaks connected clients (never deletes data).
	// +optional
	breakClients bool,
	// Custom domain for the client (e.g. tabletap.asoc.pro); verified after deploy.
	// +optional
	hostname string,
) (string, error) {
	serverOut, err := m.PublishServer(ctx, src, stdbToken, dbName, resetData, breakClients)
	if err != nil {
		return "", fmt.Errorf("server publish failed, client not deployed: %w", err)
	}
	clientOut, err := m.PublishClient(ctx, src, cfToken, cfAccountId, maincloudWsUri, dbName, hostname)
	if err != nil {
		return "", fmt.Errorf("client deploy failed (server was published): %w", err)
	}
	out := serverOut + "\n" + clientOut
	if hostname != "" {
		report, err := m.VerifyDns(ctx, cfToken, cfAccountId, hostname)
		if err != nil {
			return "", fmt.Errorf("deployed, but DNS verification failed: %w", err)
		}
		out += "\n" + report
	}
	return out, nil
}

// verifyScript checks a Workers custom domain end to end via the Cloudflare
// API. Inputs come from the environment (never interpolated into the script):
// TT_HOSTNAME, TT_WORKER, CLOUDFLARE_API_TOKEN, CLOUDFLARE_ACCOUNT_ID.
const verifyScript = `set -u
fail() { echo "FAIL: $*"; exit 1; }
api() { curl -fsS -H "Authorization: Bearer $CLOUDFLARE_API_TOKEN" "https://api.cloudflare.com/client/v4$1"; }

# 1. Find the zone: try the hostname, then each parent domain.
zone_id=""; cand="$TT_HOSTNAME"
while [ "${cand#*.}" != "$cand" ]; do
  r=$(api "/zones?name=$cand") || fail "Cloudflare zone lookup failed (check token permissions: Zone read)"
  zone_id=$(echo "$r" | jq -r '.result[0].id // empty')
  [ -n "$zone_id" ] && break
  cand="${cand#*.}"
done
[ -n "$zone_id" ] || fail "no Cloudflare zone for $TT_HOSTNAME on this account"
echo "zone:      $cand ($zone_id)"

# 2. The hostname must be attached to the worker as a custom domain.
r=$(api "/accounts/$CLOUDFLARE_ACCOUNT_ID/workers/domains?hostname=$TT_HOSTNAME") || fail "workers domains lookup failed (check token permissions: Workers edit)"
svc=$(echo "$r" | jq -r '.result[0].service // empty')
[ -n "$svc" ] || fail "$TT_HOSTNAME is not attached to any worker"
[ "$svc" = "$TT_WORKER" ] || fail "$TT_HOSTNAME is attached to worker '$svc', expected '$TT_WORKER'"
echo "worker:    $TT_HOSTNAME -> $svc"

# 3. If a DNS record is listed it must be proxied.
r=$(api "/zones/$zone_id/dns_records?name=$TT_HOSTNAME") || fail "DNS record lookup failed (check token permissions: DNS read)"
n=$(echo "$r" | jq '.result | length')
if [ "$n" -gt 0 ]; then
  [ "$(echo "$r" | jq -r '.result[0].proxied')" = "true" ] || fail "DNS record for $TT_HOSTNAME is not proxied"
  echo "dns:       record present, proxied"
else
  echo "dns:       no record listed (managed by the Workers custom domain)"
fi

# 4. It must actually answer over HTTPS (allow time for propagation).
code=000
for i in 1 2 3 4 5 6; do
  code=$(curl -s -o /dev/null -w '%{http_code}' "https://$TT_HOSTNAME/") || true
  [ "$code" = "200" ] && break
  sleep 5
done
[ "$code" = "200" ] || fail "https://$TT_HOSTNAME/ returned HTTP $code"
echo "https:     200 OK"
echo "OK: $TT_HOSTNAME verified"
`

// VerifyDns checks that hostname is attached to the tabletap worker as a
// custom domain, that its DNS is in order, and that it serves HTTP 200.
// Fails with a non-zero exit on any mismatch.
//
//	dagger -m ci call verify-dns --cf-token env:CF_TOKEN --cf-account-id env:CF_ACCOUNT_ID --hostname tabletap.asoc.pro
// +cache="never"
func (m *TabletapCi) VerifyDns(
	ctx context.Context,
	// Cloudflare API token (Workers edit, Zone read, DNS read).
	cfToken *dagger.Secret,
	// Cloudflare account ID.
	cfAccountId *dagger.Secret,
	// Hostname to verify, e.g. tabletap.asoc.pro.
	hostname string,
) (string, error) {
	return dag.Container().
		From("alpine:3").
		WithExec([]string{"apk", "add", "--no-cache", "curl", "jq"}).
		WithSecretVariable("CLOUDFLARE_API_TOKEN", cfToken).
		WithSecretVariable("CLOUDFLARE_ACCOUNT_ID", cfAccountId).
		WithEnvVariable("TT_HOSTNAME", hostname).
		WithEnvVariable("TT_WORKER", workerName).
		WithEnvVariable("CACHEBUSTER", time.Now().String()).
		WithExec([]string{"sh", "-c", verifyScript}).
		Stdout(ctx)
}
