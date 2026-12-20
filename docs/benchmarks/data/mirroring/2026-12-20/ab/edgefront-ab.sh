#!/usr/bin/env bash
# Given to `edgefront-bench mirroring` as --edgefront for ab/scenario.toml:
# starts the build without the mirror's thread ($EDGEFRONT_NO_THREAD) for
# the mode with sample_per_million = 999999, and this build
# ($EDGEFRONT_THREAD) for the others. Both builds take the same arguments:
# `proxy --config FILE`.
set -euo pipefail
config=
prev=
for a in "$@"; do
    [ "$prev" = --config ] && config=$a
    prev=$a
done
if [ -n "$config" ] && grep -q '"sample_per_million":999999[,}]' "$config"; then
    exec "$EDGEFRONT_NO_THREAD" "$@"
fi
exec "$EDGEFRONT_THREAD" "$@"
