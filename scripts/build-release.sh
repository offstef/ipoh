#!/usr/bin/env bash
# Builds Ipoh for the given Rust targets and puts one archive for each in dist/,
# with its checksum, if the tests pass. Needs rustup, cargo-zigbuild and zig, which lets a Linux
# machine build the Mac programs too.
#
#   scripts/build-release.sh x86_64-unknown-linux-musl aarch64-apple-darwin
set -euo pipefail
cd "$(dirname "$0")/.."

toolchain=1.99.1
read -r version _ < <(scripts/version.sh)
echo "building version $version"

rustup toolchain install "$toolchain" --profile minimal --no-self-update
rustup target add --toolchain "$toolchain" "$@"

# Lightly optimized, because the tests are slow without it and Tangled stops a build
# after 15 minutes.
CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_PROFILE_DEV_DEBUG=0 \
  RUSTUP_TOOLCHAIN="$toolchain" cargo test --locked

mkdir -p dist
for target in "$@"; do
  IPOH_VERSION="$version" RUSTUP_TOOLCHAIN="$toolchain" CARGO_PROFILE_RELEASE_STRIP=symbols \
    cargo zigbuild --release --locked --target "$target"

  name="ipoh-v$version-$target"
  rm -rf "dist/$name"
  mkdir "dist/$name"
  cp "target/$target/release/ipoh" LICENSE README.md config.example.toml "dist/$name/"
  tar -C dist -czf "dist/$name.tar.gz" "$name"
  rm -rf "dist/$name"
  if command -v sha256sum >/dev/null; then
    (cd dist && sha256sum "$name.tar.gz" >"$name.tar.gz.sha256")
  else
    (cd dist && shasum -a 256 "$name.tar.gz" >"$name.tar.gz.sha256")
  fi
done
ls -l dist
