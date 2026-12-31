# Backlog

Ideas and planned work, roughly in priority order. Move an item to
`CHANGELOG.md` (under Unreleased) when it ships.

## More waiting-update checks

Overview shows waiting updates for dnf, Flatpak, Homebrew, npm, pip3, snap,
macOS system updates and rustup
(`src-tauri/src/checks.rs`). Sources without a check show a dashed tag. Add
checks for more of them, each with a parser and fixture:

- `fwupdmgr get-updates` (firmware); needs a fixture with an update
- pnpm, Yarn and Bun global packages (`pnpm outdated -g` fails without a
  global manifest)
- Verify the macOS `softwareupdate --list` and Homebrew parsers against real
  output; their fixtures are hand-written.
- The Homebrew check is only accurate after `brew update`; consider running
  it first.
- The Flatpak check needs network; offline shows "couldn't check".

## Move CI and Linux release builds off ubuntu-22.04

GitHub is retiring the ubuntu-22.04 runners (Topgrade v18 moved its own builds
to 24.04 for the same reason). `check.yml` and the Linux job in `release.yml`
still use `ubuntu-22.04`. Switch both to `ubuntu-24.04`, check the Tauri
system packages still install, and note in the changelog that the AppImage
and deb then need a newer glibc (fine on current Fedora; drops Ubuntu 22.04,
Debian 12 and RHEL 9).
