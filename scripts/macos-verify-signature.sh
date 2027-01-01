#!/usr/bin/env bash
# For a self-signed certificate codesign writes the chain anchor as "certificate root"
# (the leaf is the root), not "certificate leaf"; both pin the same certificate.
# Usage: macos-verify-signature.sh <Topgrade GUI.app | .dmg> [designated-requirement-out-file]
# Prints the public signature details and fails unless the app is signed with
# the committed certificate (stable designated requirement), hardened runtime
# on, and the signature verifies. Works for a .app or the app inside a .dmg.
set -euo pipefail
cd "$(dirname "$0")/.."
target=${1:?usage: $0 <app|dmg> [dr-out-file]}
dr_out=${2:-}

bundle_id=$(jq -r .identifier src-tauri/tauri.conf.json)
sha1=$(openssl x509 -in src-tauri/macos-signing/public-cert.pem -noout -fingerprint -sha1 \
  | cut -d= -f2 | tr -d : | tr A-Z a-z)
expected="designated => identifier \"$bundle_id\" and certificate root = H\"$sha1\""

mnt=""
cleanup() { [ -z "$mnt" ] || hdiutil detach "$mnt" -quiet || true; }
trap cleanup EXIT
app=$target
if [[ $target == *.dmg ]]; then
  mnt=$(mktemp -d)
  hdiutil attach "$target" -nobrowse -readonly -mountpoint "$mnt" -quiet
  app=$(find "$mnt" -maxdepth 1 -name '*.app' | head -n1)
fi
[ -d "$app" ] || { echo "::error::No .app found in $target"; exit 1; }

echo "== $target"
echo "-- codesign -d -r-"
actual=$(codesign -d -r- "$app" 2>&1 | grep '^designated' || true)
codesign -d -r- "$app" 2>&1 || true
echo "-- codesign -dv"
details=$(codesign -dv --verbose=4 "$app" 2>&1 || true)
echo "$details"
echo "-- codesign --verify --deep --strict"
codesign --verify --deep --strict --verbose=2 "$app"

fail=0
if grep -q 'Signature=adhoc' <<< "$details"; then echo "::error::ad-hoc signature"; fail=1; fi
grep -q 'flags=.*runtime' <<< "$details" || { echo "::error::hardened runtime is not enabled"; fail=1; }
if [ "$actual" != "$expected" ]; then
  echo "::error::designated requirement mismatch"
  echo "expected: $expected"
  echo "actual:   $actual"
  fail=1
fi
[ "$fail" = 0 ] || exit 1
[ -z "$dr_out" ] || echo "$actual" >> "$dr_out"
echo "OK: $actual"
