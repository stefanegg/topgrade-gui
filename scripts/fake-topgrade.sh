#!/usr/bin/env bash
# Dev-only stand-in for topgrade that asks for input, to test the waiting
# state (tray pulse, notification, Dock bounce). Debug builds use it when
# TOPGRADE_GUI_BIN points here:
#   TOPGRADE_GUI_BIN="$PWD/scripts/fake-topgrade.sh" pnpm tauri dev
# DELAY=<seconds> sets the pause before each prompt (default 6).
# Its "Hermes Agent" step fails like the real one on a Mac, unless
# `hermes_agent` is in `[misc] disable` of topgrade's config (Settings →
# Skipped steps).

if [ "$1" = "--version" ]; then
  echo "topgrade 0.0.0-fake"
  exit 0
fi

# Settings asks for the step list with an invalid --disable; the fake has
# none, so the app falls back to its built-in list.
if [ "$1" = "--disable" ]; then
  echo "error: invalid value '$2' for '--disable <STEP>...'" >&2
  exit 2
fi

delay=${DELAY:-6}
config="${XDG_CONFIG_HOME:-$HOME/.config}/topgrade.toml"
[ -f "$config" ] || config="${XDG_CONFIG_HOME:-$HOME/.config}/topgrade/topgrade.toml"
skip_hermes=
if [ -f "$config" ] && sed -n '/^\[misc\]/,/^\[/p' "$config" | grep -q '^disable *=.*"hermes_agent"'; then
  skip_hermes=1
fi

header() {
  printf '\n── %s - %s ──────────────────────────────────────────────────\n\n' "$(date +%H:%M:%S)" "$1"
}

header "System update"
echo "Checking for updates..."
sleep 1
echo "Needs administrator rights."
sleep "$delay"
printf '[sudo] password for %s: ' "${USER:-user}"
read -rs _
echo
echo "Thanks (the password is discarded)."

header "Fake packages"
echo "Upgrading foo 1.0 -> 1.1"
sleep 1
printf 'Proceed with removal of old versions? [y/N]: '
sleep "$delay"
read -r _
echo "Done."

header "Flaky step"
echo "error: something went wrong"
sleep 1
sleep "$delay"
printf 'Retry? (y)es/(N)o/(s)hell/(q)uit '
read -r _
echo

if [ -z "$skip_hermes" ]; then
  header "Hermes Agent"
  echo "Command failed: \`hermes update\`"
  echo "\`hermes\` failed: exit status: 2"
  sleep "$delay"
  printf 'Retry? (y)es/(N)o/(s)hell/(q)uit '
  read -r _
  echo
fi

header "Summary"
echo "System update: OK"
echo "Fake packages: OK"
echo "Flaky step: FAILED"
if [ -z "$skip_hermes" ]; then echo "Hermes Agent: FAILED"; fi
