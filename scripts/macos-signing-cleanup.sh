#!/usr/bin/env bash
# CI only: removes the temporary signing keychain and the certificate trust
# created by scripts/macos-signing-setup.sh. Best effort, never fails the job.
cd "$(dirname "$0")/.." || exit 0
security remove-trusted-cert src-tauri/macos-signing/public-cert.pem 2>/dev/null || true
if [ -n "${MACOS_SIGNING_KEYCHAIN:-}" ]; then
  security delete-keychain "$MACOS_SIGNING_KEYCHAIN" 2>/dev/null || true
fi
rm -f "${RUNNER_TEMP:-/nonexistent}/signing.p12"
exit 0
