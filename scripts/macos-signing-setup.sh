#!/usr/bin/env bash
# CI only (macOS runner): imports the self-signed code-signing identity from the
# MACOS_SIGNING_CERTIFICATE / MACOS_SIGNING_CERTIFICATE_PASSWORD secrets into a
# temporary keychain, lets codesign use it without prompts, proves that it signs
# with the expected certificate, and exports APPLE_SIGNING_IDENTITY (its SHA-1)
# and MACOS_SIGNING_KEYCHAIN to the following steps. Fails hard on any problem,
# so a release can never fall back to an ad-hoc signature.
# Undo with scripts/macos-signing-cleanup.sh.
set -euo pipefail
cd "$(dirname "$0")/.."

: "${MACOS_SIGNING_CERTIFICATE:?secret MACOS_SIGNING_CERTIFICATE is not set}"
: "${MACOS_SIGNING_CERTIFICATE_PASSWORD:?secret MACOS_SIGNING_CERTIFICATE_PASSWORD is not set}"
: "${RUNNER_TEMP:?}" "${GITHUB_ENV:?}"

# Every security/codesign call gets a hard time limit and no stdin, so a hidden
# UI prompt fails the step quickly instead of hanging it.
run() {
  local t=$1; shift
  echo "+ $1 ${2:-} (limit ${t}s)"
  perl -e 'alarm shift; exec @ARGV or die "exec: $!"' "$t" "$@" < /dev/null \
    || { echo "::error::failed or timed out after ${t}s: $1 ${2:-}"; exit 1; }
}

PUBLIC_CERT=src-tauri/macos-signing/public-cert.pem
expected_sha1=$(openssl x509 -in "$PUBLIC_CERT" -noout -fingerprint -sha1 | cut -d= -f2 | tr -d : | tr a-z A-Z)

keychain="$RUNNER_TEMP/topgrade-gui-signing.keychain-db"
keychain_pw=$(openssl rand -hex 24)
echo "::add-mask::$keychain_pw"

run 20 security create-keychain -p "$keychain_pw" "$keychain"
# Never auto-lock while the build runs.
run 20 security set-keychain-settings "$keychain"
run 20 security unlock-keychain -p "$keychain_pw" "$keychain"
echo "MACOS_SIGNING_KEYCHAIN=$keychain" >> "$GITHUB_ENV"

p12="$RUNNER_TEMP/signing.p12"
trap 'rm -f "$p12"' EXIT
printf '%s' "$MACOS_SIGNING_CERTIFICATE" | base64 --decode > "$p12"
run 60 security import "$p12" -k "$keychain" -P "$MACOS_SIGNING_CERTIFICATE_PASSWORD" -f pkcs12 \
  -T /usr/bin/codesign -T /usr/bin/security
rm -f "$p12"

# Key access without a UI prompt: allow Apple tools to use the private key.
run 60 security set-key-partition-list -S apple-tool:,apple: -s -k "$keychain_pw" "$keychain" > /dev/null

# Make the keychain visible to codesign (search list + default).
# shellcheck disable=SC2046
run 20 security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')
run 20 security default-keychain -d user -s "$keychain"

# No trust-settings change: that can pop up an auth dialog that never returns on
# a headless runner. codesign signs with an untrusted self-signed identity, and
# the designated requirement (certificate leaf hash) doesn't need trust.

# The imported identity must be exactly the certificate committed in the repo.
echo "Checking imported identity"
identities=$(perl -e 'alarm 30; exec @ARGV' security find-identity -p codesigning "$keychain" < /dev/null)
if ! grep -q "$expected_sha1" <<< "$identities"; then
  echo "::error::The imported signing identity does not match $PUBLIC_CERT (expected SHA-1 $expected_sha1)."
  echo "$identities" | sed -E 's/^( *[0-9]+\) )[0-9A-F]{40}/\1<sha1>/' # no secrets here, but keep it short
  exit 1
fi

# Probe: sign a scratch binary non-interactively, hardened runtime, and make
# sure the result is certificate-based (not ad-hoc).
probe="$RUNNER_TEMP/signing-probe"
cp /usr/bin/true "$probe"
run 60 codesign --force --sign "$expected_sha1" --keychain "$keychain" --options runtime --timestamp=none "$probe"
info=$(codesign -dv "$probe" 2>&1 < /dev/null)
rm -f "$probe"
if grep -q 'Signature=adhoc' <<< "$info" || ! grep -q 'flags=.*runtime' <<< "$info"; then
  echo "::error::Probe signature is ad-hoc or lacks the hardened runtime."
  exit 1
fi

echo "APPLE_SIGNING_IDENTITY=$expected_sha1" >> "$GITHUB_ENV"
echo "Signing identity ready (SHA-1 $expected_sha1)."
