#!/bin/sh
# Regenerate client/src/module_bindings from the server module (SpacetimeDB 2.x)
# and republish it to a local SpacetimeDB. Requires a local `spacetime` CLI of
# the version pinned in ci/main.go (spacetimeVersion). Without a local CLI, use
# `make bindings` (Dagger) instead.
set -e

spacetime generate --lang typescript --out-dir client/src/module_bindings --module-path server --yes

git checkout -p client/src/module_bindings/

cd server
spacetime publish tabletap --server localhost --delete-data=always --yes
