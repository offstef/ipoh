#!/bin/sh
# Installs Ipoh:
#
#   curl -fsSL https://tangled.org/stefs.tngl.sh/ipoh/raw/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/offstef/ipoh/main/install.sh | sh -s github
#
# It downloads the program for this system from Tangled, or from GitHub with the
# second command, and checks it. If that site does not have it, it tries the other
# one, and then builds Ipoh from source, which needs git and Rust. Settings:
#   IPOH_VERSION      the version to install, such as 0.1.0
#   IPOH_INSTALL_DIR  where to put it, instead of ~/.local/bin
set -eu

# Used when the latest version cannot be looked up.
fallback_version=1.0.0

# The owner's permanent id, stefs.tngl.sh now, so that a new handle breaks nothing.
tangled="https://tangled.org/did:plc:4sijggpkh4b6iebh6mgj3smr/ipoh"
# The repository's own permanent id, to look up its releases.
tangled_tags="https://api.tangled.org/xrpc/org.tangled.temp.git.listTags?repo=did:plc:dl4tnsh3ss43mrn7uimgelvi&limit=100"
github="https://github.com/offstef/ipoh"
github_latest="https://api.github.com/repos/offstef/ipoh/releases/latest"

fail() {
  echo "error: $*" >&2
  exit 1
}

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --connect-timeout 15 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -q -T 15 -O "$2" "$1"
  else
    fail "install curl or wget first"
  fi
}

checksum() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d ' ' -f 1
  else
    fail "install sha256sum or shasum first"
  fi
}

# Prints the newest version that a site has the files of. On Tangled the checksum for
# this system is uploaded last, so a release that is still being made does not count.
latest_version() {
  if [ "$1" = github ]; then
    fetch "$github_latest" "$tmp/latest" 2>/dev/null || return 0
    sed -n 's/.*"tag_name": *"v\([0-9.]*\)".*/\1/p' "$tmp/latest" | head -n 1
  else
    fetch "$tangled_tags" "$tmp/tags" 2>/dev/null || return 0
    grep -oE '"ipoh-v[0-9]+\.[0-9]+\.[0-9]+-'"${target:-aarch64-apple-darwin}"'\.tar\.gz\.sha256"' "$tmp/tags" |
      sed 's/^"ipoh-v//; s/-.*//' | sort -t . -k 1,1n -k 2,2n -k 3,3n | tail -n 1
  fi
}

# Prints the name of this system in the files of a release, or nothing.
this_target() {
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) echo aarch64-apple-darwin ;;
    Linux-x86_64 | Linux-amd64) echo x86_64-unknown-linux-musl ;;
    Linux-aarch64 | Linux-arm64) echo aarch64-unknown-linux-musl ;;
  esac
}

# Puts the ready-made program of a site at $tmp/ipoh, or returns 1 if there is none.
download() {
  version="${IPOH_VERSION:-$(latest_version "$1")}"
  version="${version:-$fallback_version}"
  version="${version#v}"
  name="ipoh-v$version-$target"
  case "$1" in
    github) url="$github/releases/download/v$version/$name.tar.gz" ;;
    *) url="$tangled/tags/v$version/download/$name.tar.gz" ;;
  esac
  echo "Downloading Ipoh $version for $target from $1"
  if ! fetch "$url" "$tmp/ipoh.tar.gz" || ! fetch "$url.sha256" "$tmp/ipoh.sha256"; then
    echo "Could not download $url"
    return 1
  fi

  # A file that does not match is an error, never a reason to try another way.
  expected="$(cut -d ' ' -f 1 <"$tmp/ipoh.sha256")"
  [ "$(checksum "$tmp/ipoh.tar.gz")" = "$expected" ] || fail "the checksum of $name.tar.gz does not match"
  tar -xzf "$tmp/ipoh.tar.gz" -C "$tmp"
  mv "$tmp/$name/ipoh" "$tmp/ipoh"
}

build() {
  version="${IPOH_VERSION:-${version:-$(latest_version tangled)}}"
  version="${version:-$fallback_version}"
  version="${version#v}"
  echo "Building Ipoh $version from source, which takes a few minutes"
  command -v git >/dev/null 2>&1 || fail "building needs git"
  command -v cargo >/dev/null 2>&1 || fail "building needs Rust: see https://rustup.rs, then run this again"
  for repo in "$tangled" "$github"; do
    rm -rf "$tmp/source"
    git -c advice.detachedHead=false clone --quiet --depth 1 --branch "v$version" "$repo" "$tmp/source" && break
  done
  [ -d "$tmp/source" ] || fail "could not get version $version"
  (cd "$tmp/source" && CARGO_TARGET_DIR="$tmp/target" IPOH_VERSION="$version" cargo build --release --locked)
  mv "$tmp/target/release/ipoh" "$tmp/ipoh"
}

# In a function, so that a script cut off while downloading does nothing.
main() {
  dir="${IPOH_INSTALL_DIR:-$HOME/.local/bin}"
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  trap 'exit 1' INT TERM

  version=""
  target="$(this_target)"
  first="${1:-tangled}"
  case "$first" in
    tangled) second=github ;;
    github) second=tangled ;;
    *) fail "install from tangled or github, not $first" ;;
  esac
  if [ -z "$target" ]; then
    echo "There is no ready-made Ipoh for $(uname -s) $(uname -m)."
    build
  else
    download "$first" || download "$second" || build
  fi

  chmod 755 "$tmp/ipoh"
  installed="$("$tmp/ipoh" --version)" || fail "the new program does not run on this system"
  mkdir -p "$dir"
  # Copied next to the old one first, so that an update replaces it in one step.
  cp "$tmp/ipoh" "$dir/.ipoh.new"
  mv "$dir/.ipoh.new" "$dir/ipoh"

  echo "Installed $installed in $dir/ipoh"
  case ":$PATH:" in
    *":$dir:"*) ;;
    *) echo "$dir is not in your PATH. Add this to your shell's config: export PATH=\"$dir:\$PATH\"" ;;
  esac
}

main "$@"
