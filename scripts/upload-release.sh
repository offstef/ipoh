#!/usr/bin/env bash
# Tags the commit of this version on Tangled and attaches the files in dist/ to
# the tag. Runs in the release workflow on x86-64 Linux. Tangled gives a pipeline
# no write access to its repository, so this needs one secret, set in the
# repository's Settings > Pipelines: RELEASE_APP_PASSWORD, an app password for the
# account below, never its main password.
set -euo pipefail
cd "$(dirname "$0")/.."

account=stefs.tngl.sh

if [ -z "${RELEASE_APP_PASSWORD:-}" ]; then
  echo "add RELEASE_APP_PASSWORD in Settings > Pipelines > Secrets" >&2
  exit 1
fi

read -r version commit < <(scripts/version.sh)
tag="v$version"
remote="https://$TANGLED_REPO_KNOT/$TANGLED_REPO_REPO_DID"

# A run started by hand can be for any branch, but only main is released.
git fetch --quiet origin main
if ! git merge-base --is-ancestor HEAD FETCH_HEAD; then
  echo "this commit is not on main, so nothing is released"
  exit 0
fi

# Tangled's own command line tool, at a fixed version and checksum because it
# gets the password.
cli=tangled-v0.1.0-x86_64-linux
cli_sha256=944590f226f60447f89186feb1c06287eb1460843dacec5753e415081a0edb73

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
curl -fsSL -o "$work/cli.tar.gz" \
  "https://tangled.org/tangled.org/core/tags/cli-v0.1.0/download/$cli.tar.gz"
echo "$cli_sha256  $work/cli.tar.gz" | sha256sum -c -
tar -xzf "$work/cli.tar.gz" -C "$work"
tangled="$work/$cli/bin/tangled"

# Keeps the login in the folder that is deleted at the end.
export TANGLED_STATE_DIR="$work/state" TANGLED_CONFIG_DIR="$work/state" TANGLED_CACHE_DIR="$work/state"
TANGLED_PASSWORD="$RELEASE_APP_PASSWORD" "$tangled" auth login "$account"

existing="$(git ls-remote "$remote" "refs/tags/$tag" "refs/tags/$tag^{}" | tail -n 1 | cut -f 1)"
if [ -z "$existing" ]; then
  git -c credential.helper= -c credential.helper="!$tangled git credential" \
    push "$remote" "$commit:refs/tags/$tag"
elif [ "$existing" != "$commit" ]; then
  echo "$tag is already another commit, $existing" >&2
  exit 1
fi

# Files of two builds must not be mixed, since the checksums would not match. Another
# workflow uploads those of other systems, so only the names in dist/ count.
tags="$(curl -fsSL "https://api.tangled.org/xrpc/org.tangled.temp.git.listTags?repo=$TANGLED_REPO_REPO_DID&limit=100")"
uploaded=0
files=0
for file in dist/*.tar.gz dist/*.tar.gz.sha256; do
  files=$((files + 1))
  if grep -qF "\"$(basename "$file")\"" <<<"$tags"; then
    uploaded=$((uploaded + 1))
  fi
done
if [ "$uploaded" -eq "$files" ]; then
  echo "these files of $tag are released already"
  exit 0
elif [ "$uploaded" -gt 0 ]; then
  echo "$tag has only some of these files: delete those on Tangled, then run this again" >&2
  exit 1
fi

# The checksums go last, because install.sh takes them as the sign that the
# release is complete for a system.
"$tangled" artifact upload --repo "$TANGLED_REPO_REPO_DID" --tag "$tag" dist/*.tar.gz
"$tangled" artifact upload --repo "$TANGLED_REPO_REPO_DID" --tag "$tag" dist/*.tar.gz.sha256
