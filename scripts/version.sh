#!/usr/bin/env bash
# Prints the version to release and the commit it is for, such as
# "0.0.3 1f77f56...". Both follow from the history alone, so Tangled and GitHub
# give the same number to the same commit without telling each other.
#
# A commit that changes the version in Cargo.toml gets that version. Every later
# commit that changes the app adds one to its last number. Others, such as those
# that only change the README, add nothing.
set -euo pipefail
cd "$(dirname "$0")/.."

app=(src Cargo.toml Cargo.lock config.example.toml)

if [ "$(git rev-parse --is-shallow-repository)" = true ]; then
  git fetch --quiet --unshallow origin >&2
fi
written="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
start="$(git log -1 --format=%H -G'^version = ' -- Cargo.toml)"
commit="$(git log -1 --format=%H -- "${app[@]}")"
added="$(git rev-list --count "$start..$commit" -- "${app[@]}")"
echo "${written%.*}.$((${written##*.} + added)) $commit"
