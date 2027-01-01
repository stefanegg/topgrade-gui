# Topgrade GUI

A desktop wrapper for [topgrade](https://github.com/topgrade-rs/topgrade) (Tauri + Svelte), for Linux and macOS. Developed and tested on Fedora KDE and macOS.

![Topgrade GUI after a finished run: a one-sentence summary, then every updated package with its old and new version, grouped into Apps and System and tools, with filters and search; the terminal output is in a drawer at the bottom](docs/screenshot.png)

- Runs topgrade in an embedded terminal (type sudo passwords and answers there)
- Shows what was updated after each run: every package with old → new version, grouped into apps, system and firmware, with search and copy
- Splits the output into steps with status and duration; the full terminal output is one click away
- Asks for sudo passwords in the app, and says when a restart is needed
- Skip steps that can't work on your machine (Settings → Skipped steps, or from a failed step's results); saved in topgrade's own config, so terminal runs skip them too
- Light, dark or system theme
- Keeps the last 12 runs with their logs and summaries (History)
- Lives in the tray: last update, Update everything, and a reminder when an update is overdue
- Zoom the terminal font with Shift + mouse wheel (remembered)
- Updates itself from signed GitHub Releases (asks first)

Requires `topgrade` on your login shell's `PATH`. Builds are provided for Linux x86_64 (RPM, deb, AppImage) and macOS on Apple Silicon.

> **Note:** this is an unofficial personal project, not affiliated with the topgrade project, and published as is. There is no support, and issues and pull requests are not monitored. Feel free to fork it.

## Install

Download the latest installer from the [Releases](https://github.com/stefanegg/topgrade-gui/releases) page:

- **Fedora / RPM-based:** `sudo dnf install ./Topgrade.GUI-*.rpm`
- **Debian / Ubuntu:** `sudo apt install ./Topgrade.GUI_*.deb`
- **Other Linux:** make the `.AppImage` executable and run it
- On GNOME, the tray icon needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/).
- **macOS (Apple Silicon):** open the `.dmg` and copy the app to `/Applications` before the first launch (the login item points to the app's location). The build is not notarized by Apple, so Gatekeeper blocks the first start. Either right-click the app → Open → Open, or allow it in System Settings → Privacy & Security → "Open Anyway". If macOS says the app is damaged, remove the download quarantine flag:

  ```bash
  xattr -dr com.apple.quarantine "/Applications/Topgrade GUI.app"
  ```

The app then keeps itself up to date, see [Auto-update](#auto-update).

## Build from source

### macOS

```bash
pnpm install
pnpm build:mac
```

Outputs `src-tauri/target/release/bundle/macos/Topgrade GUI.app` and a `.dmg` in `bundle/dmg/`. Copy the app to `/Applications` before the first launch (the login item points to the app's location). A locally built app runs without Gatekeeper prompts.

### Fedora

Build dependencies:

```bash
sudo dnf install webkit2gtk4.1-devel openssl-devel curl wget file libappindicator-gtk3-devel librsvg2-devel libxdo-devel
sudo dnf group install c-development
```

Plus Rust (rustup), Node.js and pnpm. Then:

```bash
pnpm install
pnpm build:linux
sudo dnf install ./src-tauri/target/release/bundle/rpm/*.rpm
```

An AppImage is also built in `bundle/appimage/`.

## Develop

```bash
pnpm tauri dev
```

Dev builds have a "Replay fixture…" menu that plays the logs in `src-tauri/tests/fixtures/` through the UI. Tests: `cd src-tauri && cargo test`.

To test input prompts (tray pulse, notification), run a fake topgrade that asks for a sudo password, a yes/no and a retry: `TOPGRADE_GUI_BIN="$PWD/scripts/fake-topgrade.sh" pnpm tauri dev`. Only debug builds honour the variable; `DELAY=<seconds>` sets the pause before each prompt (default 6).

### macOS code signing

macOS builds are signed with a self-signed certificate ("Topgrade GUI Code Signing", public part in `src-tauri/macos-signing/public-cert.pem`, SHA-1 `66:03:3E:96:51:C6:25:B9:89:4F:E7:D8:45:14:20:C8:61:AD:EC:3B`, expires 29 Dec 2036), with hardened runtime, not notarized. Every release therefore has the same designated requirement: `identifier "dev.topgradegui.desktop" and certificate root = H"<sha1 of the certificate>"` (codesign calls the certificate "root" because it is self-signed and its own anchor; it pins exactly this certificate). macOS ties privacy permissions (App Management etc.) to that requirement, so they survive updates.

- Repository secrets: `MACOS_SIGNING_CERTIFICATE` (base64 of the password-protected `.p12`, created with macOS-compatible encryption, e.g. `openssl pkcs12 -export -legacy ...`) and `MACOS_SIGNING_CERTIFICATE_PASSWORD`. They are only used by `release.yml` and `macos-test-build.yml` (tag pushes and manual runs, never pull requests or forks). `scripts/macos-signing-setup.sh` imports them into a temporary keychain (every call time-limited, no trust-settings change, which can hang on a headless runner), allows `codesign` to use the key without prompts and checks the identity matches `public-cert.pem`; `scripts/macos-signing-cleanup.sh` removes it again.
- The macOS release job fails before building (so it uploads nothing and never falls back to ad-hoc) if a secret is missing, the identity differs from the committed certificate, or a probe signature is ad-hoc or lacks the hardened runtime. After the build it verifies the app and dmg (designated requirement, hardened runtime, strict verification) and fails the job otherwise. The run prints `codesign -d -r-`, `codesign -dv` and the verification result (`scripts/macos-verify-signature.sh`).
- Comparing two builds: run the **macOS test build** workflow (Actions, manual, input: ref) twice. It builds, signs and verifies but publishes nothing (no tag, release, `latest.json` or updater artifacts). The designated requirement is in each run summary and in the `designated-requirement.txt` artifact; they must be identical. Locally: `codesign -d -r- "/Applications/Topgrade GUI.app"`.

**Rotating the certificate** (expiry, or the key leaked):

1. Create a new code-signing certificate (CN `Topgrade GUI Code Signing`, Code Signing extended key usage) and export it as a `.p12`; keep the backup and the private key outside the repo.
2. Replace `src-tauri/macos-signing/public-cert.pem` with the new public certificate and update the SHA-1 above (the scripts derive everything from the PEM).
3. Update both repository secrets.
4. Release as usual and check the printed designated requirement.

After a rotation the designated requirement changes, so macOS treats the app as a new one. Users must: (a) update as usual (the updater signature is unchanged; the update installs, but macOS treats the app as new), (b) in System Settings → Privacy & Security remove the old "Topgrade GUI" entries (e.g. App Management) and allow the new one when asked. If the old certificate leaked, also tell users not to trust builds signed with it. Rotating is not needed for an expired certificate to keep already-installed apps running, but do it before expiry so updates stay consistent. The Tauri updater signature key is independent and unaffected.

The first release that switches from ad-hoc to this certificate changes the requirement once, so users must remove the old App Management entry and allow the app once more.

## Versioning and releases

The app version is derived from git tags at build time (`src-tauri/build.rs`) and shown in Settings: a tagged commit `v1.2.3` is `1.2.3`; later commits are `1.2.3-dev.N+gSHA`; uncommitted changes add `+dirty`. Without any `v*` tag it falls back to the version in `Cargo.toml`.

To release, add entries under `Unreleased` in `CHANGELOG.md`, then run `scripts/release.sh X.Y.Z` from a clean tree. It writes the version into `package.json`, `Cargo.toml`, `Cargo.lock` and `tauri.conf.json`, dates the changelog entry, commits and tags `vX.Y.Z`. Building that tag (`pnpm tauri build`) gives bundle file names and an in-app version that all read `X.Y.Z`. Publish with `git push --follow-tags`: pushing the tag starts `.github/workflows/release.yml`, which builds the Linux (AppImage, deb, rpm) and macOS (dmg) installers and attaches them to a GitHub Release with the changelog section as notes. To (re)build an existing tag, run the workflow manually with the tag name.

## Auto-update

The app checks `releases/latest/download/latest.json` on GitHub (first after 2 minutes, then every 6 hours; Settings can turn this off), shows a banner in the window and an "Install Topgrade GUI …" tray item, and on confirmation downloads the update, verifies its signature against the public key in `tauri.conf.json`, installs it and restarts. AppImage and macOS builds are replaced in place; RPM and deb installs are upgraded through `pkexec` (password prompt). Updates are refused while a topgrade run is active.

Release builds are signed in CI with the `TAURI_SIGNING_PRIVATE_KEY` repository secret. The private key lives in `~/.tauri/topgrade-gui.key` on the maintainer's machine — keep a backup; without it installed apps can't be updated. Local `pnpm build:linux` / `pnpm build:mac` runs need it too (they create update artifacts): `export TAURI_SIGNING_PRIVATE_KEY=~/.tauri/topgrade-gui.key TAURI_SIGNING_PRIVATE_KEY_PASSWORD=`.

## Data

`~/Library/Application Support/dev.topgradegui.desktop/` (macOS) or `~/.local/share/dev.topgradegui.desktop/` (Linux): `settings.json` and `logs/` (raw log + JSON summary per run).

The window reopens with its last size and position (`window.json`), unless the monitor setup changed since. On Linux the app runs via XWayland so it can place its window (set `GDK_BACKEND` to override).
