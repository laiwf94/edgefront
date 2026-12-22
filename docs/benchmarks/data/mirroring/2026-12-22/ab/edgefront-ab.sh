#!/usr/bin/env bash
# Given to `edgefront-bench mirroring` as --edgefront for ab/scenario.toml:
# starts the build before the change ($EDGEFRONT_HYPER, copies through
# hyper's client) for the mode with sample_per_million = 999999, and the
# change ($EDGEFRONT_WIRE) for the others. Both builds take the same
# arguments: `proxy --config FILE`.
set -euo pipefail
config=
prev=
for a in "$@"; do
    [ "$prev" = --config ] && config=$a
    prev=$a
done
if [ -n "$config" ] && grep -q '"sample_per_million":999999[,}]' "$config"; then
    exec "$EDGEFRONT_HYPER" "$@"
fi
exec "$EDGEFRONT_WIRE" "$@"
