#!/usr/bin/env bash
set -euo pipefail
target="${1:?target required}"
case "$target" in
  x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu|x86_64-apple-darwin|aarch64-apple-darwin|universal-apple-darwin) ;;
  *) echo "Unsupported CLI target" >&2; exit 1 ;;
esac
root="src-tauri/target/$target/release"
if [[ "$target" == universal-apple-darwin ]]; then
  for arch in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --locked --release --manifest-path src-tauri/Cargo.toml --bin updainium-cli --target "$arch"
  done
  mkdir -p "$root"
  lipo -create src-tauri/target/aarch64-apple-darwin/release/updainium-cli src-tauri/target/x86_64-apple-darwin/release/updainium-cli -output "$root/updainium-cli"
  lipo -verify_arch arm64 x86_64 "$root/updainium-cli"
else
  cargo build --locked --release --manifest-path src-tauri/Cargo.toml --bin updainium-cli --target "$target"
fi
test -x "$root/updainium-cli"
if [[ "$target" == *-linux-gnu ]]; then
  highest="$(objdump -T "$root/updainium-cli" | grep -oE 'GLIBC_[0-9.]+' | sort -uV | tail -n1)"
  test -n "$highest"
  test "$(printf '%s\nGLIBC_2.35\n' "$highest" | sort -uV | tail -n1)" = GLIBC_2.35
else
  codesign --force --sign - "$root/updainium-cli"
  codesign --verify --strict "$root/updainium-cli"
fi
mkdir -p "$root/bundle/cli"
zip -j "$root/bundle/cli/updainium-cli-$target.zip" "$root/updainium-cli"
