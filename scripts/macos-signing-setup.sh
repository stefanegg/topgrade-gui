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

PUBLIC_CERT=src-tauri/macos-signing/public-cert.pem
expected_sha1=$(openssl x509 -in "$PUBLIC_CERT" -noout -fingerprint -sha1 | cut -d= -f2 | tr -d : | tr a-z A-Z)

keychain="$RUNNER_TEMP/topgrade-gui-signing.keychain-db"
keychain_pw=$(openssl rand -hex 24)
echo "::add-mask::$keychain_pw"

security create-keychain -p "$keychain_pw" "$keychain"
# Never auto-lock while the build runs.
security set-keychain-settings "$keychain"
security unlock-keychain -p "$keychain_pw" "$keychain"
echo "MACOS_SIGNING_KEYCHAIN=$keychain" >> "$GITHUB_ENV"

p12="$RUNNER_TEMP/signing.p12"
trap 'rm -f "$p12"' EXIT
printf '%s' "$MACOS_SIGNING_CERTIFICATE" | base64 --decode > "$p12"
security import "$p12" -k "$keychain" -P "$MACOS_SIGNING_CERTIFICATE_PASSWORD" -f pkcs12 \
  -T /usr/bin/codesign -T /usr/bin/security
rm -f "$p12"

# Key access without a UI prompt: allow Apple tools to use the private key.
security set-key-partition-list -S apple-tool:,apple: -s -k "$keychain_pw" "$keychain" > /dev/null

# Make the keychain visible to codesign (search list + default).
# shellcheck disable=SC2046
security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')
security default-keychain -d user -s "$keychain"

# Trust the self-signed certificate for code signing (user trust domain, removed
# by the cleanup script), so the identity counts as valid.
security add-trusted-cert -r trustRoot -p codeSign -k "$keychain" "$PUBLIC_CERT" \
  || echo "::warning::add-trusted-cert failed; relying on the signing probe below"

# The imported identity must be exactly the certificate committed in the repo.
identities=$(security find-identity -p codesigning "$keychain")
if ! grep -q "$expected_sha1" <<< "$identities"; then
  echo "::error::The imported signing identity does not match $PUBLIC_CERT (expected SHA-1 $expected_sha1)."
  echo "$identities" | sed -E 's/^( *[0-9]+\) )[0-9A-F]{40}/\1<sha1>/' # no secrets here, but keep it short
  exit 1
fi

# Probe: sign a scratch binary non-interactively, hardened runtime, and make
# sure the result is certificate-based (not ad-hoc).
probe="$RUNNER_TEMP/signing-probe"
cp /usr/bin/true "$probe"
codesign --force --sign "$expected_sha1" --keychain "$keychain" --options runtime --timestamp=none "$probe"
info=$(codesign -dv "$probe" 2>&1)
rm -f "$probe"
if grep -q 'Signature=adhoc' <<< "$info" || ! grep -q 'flags=.*runtime' <<< "$info"; then
  echo "::error::Probe signature is ad-hoc or lacks the hardened runtime."
  exit 1
fi

echo "APPLE_SIGNING_IDENTITY=$expected_sha1" >> "$GITHUB_ENV"
echo "Signing identity ready (SHA-1 $expected_sha1)."
