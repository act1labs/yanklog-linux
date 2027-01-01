# Linux Packaging And Publishing

This file is the release checklist for the native Linux app.

## What Gets Published

The Linux release artifacts are AppImages per architecture:

- `yanklog-<version>-linux-x86_64.AppImage`
- `yanklog-<version>-linux-x86_64.AppImage.sha256`
- `yanklog-<version>-linux-x86_64.AppImage.buildinfo`
- `yanklog-<version>-linux-aarch64.AppImage`
- `yanklog-<version>-linux.aarch64.AppImage.sha256`
- `yanklog-<version>-linux-aarch64.AppImage.buildinfo`

And a Flatpak repository at `linux/flatpak/`:

- `linux/flatpak/repo` — ostree repository objects
- `linux/flatpak/yanklog.flatpakrepo` — repository descriptor for `flatpak install`

The public installer reads metadata and artifacts from Cloudflare R2:

- `https://downloads.yanklog.com/install.sh`
- `https://downloads.yanklog.com/uninstall.sh`
- `https://downloads.yanklog.com/linux/latest-version.txt`
- `https://downloads.yanklog.com/linux/release-notes-<version>.txt` (optional)
- `https://downloads.yanklog.com/linux/yanklog-<version>-linux-<arch>.AppImage`
- `https://downloads.yanklog.com/linux/yanklog-<version>-linux-<arch>.AppImage.sha256`
- `https://downloads.yanklog.com/linux/yanklog-<version>-linux-<arch>.AppImage.buildinfo`

Recommended public install command:

```sh
curl -fsSLO https://downloads.yanklog.com/install.sh
less install.sh
sh install.sh --no-path-update
```

## GitHub Actions Build

Use GitHub Actions for public Linux builds. This avoids depending on a local Linux machine for release artifacts.

The AppImage jobs run inside an Ubuntu 22.04 container, even when the host runner is newer. This keeps the public AppImage baseline at roughly `glibc 2.35`, so it should run on Ubuntu 22.04 and newer distributions while still working on current distros.

Manual artifact build:

1. Push the commit you want GitHub to build.
2. Open the repository on GitHub.
3. Go to `Actions`.
4. Select `Build AppImages`.
5. Click `Run workflow`.
6. Leave `version` empty to use `apps/linux/Cargo.toml`, or enter a version such as `2.0.0`.
7. Download both workflow artifacts when the jobs finish:
   - `yanklog-appimage-x86_64.zip` (contains AppImage, checksum, buildinfo)
   - `yanklog-appimage-aarch64.zip` (contains AppImage, checksum, buildinfo)

GitHub downloads workflow artifacts as ZIP files. The publish script accepts those ZIPs directly and extracts the contained AppImage plus checksum.

Release build:

```sh
git tag v2.0.0
git push origin v2.0.0
```

Pushing a tag that starts with `v` builds and publishes both AppImages and a
self-hosted Flatpak repository to Cloudflare R2, and creates a GitHub Release
with all release assets.

Normal branch pushes do not build AppImages. The workflow only runs manually or on `v*` tags.

## Local Linux Build

For local testing on Linux:

```sh
sudo apt update
sudo apt install -y build-essential pkg-config libgtk-4-dev libadwaita-1-dev libayatana-appindicator3-dev
./script/build_linux_dev.sh
```

For a local AppImage build on Linux:

```sh
./build-appimage.sh --version 2.0.0
```

Output:

```text
dist/appimage/yanklog-2.0.0-linux-<arch>.AppImage
dist/appimage/yanklog-2.0.0-linux-<arch>.AppImage.sha256
dist/appimage/yanklog-2.0.0-linux-<arch>.AppImage.buildinfo
```

The script updates Cargo package versions when `--version` differs from the current manifest version.

## R2 Publishing

Authenticate Wrangler with the Cloudflare account that owns the R2 bucket before
publishing:

```sh
npx wrangler login
```

After you have both architecture artifacts, publish them to R2. If you downloaded artifacts from GitHub Actions, pass the ZIP files directly:

```sh
./publish-web-release.sh \
  --version 2.0.0 \
  --x86_64 ~/Downloads/yanklog-appimage-x86_64.zip \
  --aarch64 ~/Downloads/yanklog-appimage-aarch64.zip \
  --release-notes release-notes-2.0.0.txt
```

Raw local AppImage files are also supported:

```sh
./publish-web-release.sh \
  --version 2.0.0 \
  --x86_64 dist/appimage/yanklog-2.0.0-linux-x86_64.AppImage \
  --aarch64 dist/appimage/yanklog-2.0.0-linux-aarch64.AppImage
```

Use a non-default bucket only when needed:

```sh
./publish-web-release.sh \
  --version 2.0.0 \
  --x86_64 dist/appimage/yanklog-2.0.0-linux-x86_64.AppImage \
  --aarch64 dist/appimage/yanklog-2.0.0-linux-aarch64.AppImage \
  --r2-bucket yanklog-downloads
```

The publish script:

- accepts either GitHub Actions artifact ZIP files or raw local AppImage files;
- extracts ZIP inputs and validates that each contains one AppImage, checksum, and build-info file;
- uploads the Linux AppImages, checksums, and build info files to `linux/` in Cloudflare R2;
- writes `linux/latest-version.txt` to Cloudflare R2;
- uploads optional per-version release notes for the update window and `yanklog --update`;
- writes `install.sh` and `uninstall.sh` to the R2 root;
- deletes the previous published Linux version from R2 after the new upload succeeds;
- removes stale flat Linux objects from older publishing layouts;
- does not touch `yanklog-web`.

## User Updates

Users update by running the same installer again:

```sh
curl -fsSLO https://downloads.yanklog.com/install.sh
less install.sh
sh install.sh --no-path-update
```

Or from an installed app:

```sh
yanklog --update
```

The installer downloads the version from R2 `linux/latest-version.txt`, then downloads the AppImage and checksum from R2, verifies the checksum, and replaces the installed AppImage.

Build provenance is published next to each AppImage as `.buildinfo`. See [REPRODUCIBLE_BUILDS.md](REPRODUCIBLE_BUILDS.md).

## Flatpak / Flathub

yanklog is published on Flathub as
[`com.yanklog.YankLog`](https://flathub.org/apps/com.yanklog.YankLog). Flathub is the
recommended Flatpak install. Flathub builds it from the separate repository
[`flathub/com.yanklog.YankLog`](https://github.com/flathub/com.yanklog.YankLog), which
holds only the manifest and `generated-sources.json`.

Upstream Flatpak packaging lives in `packaging/flatpak/`. The `Build AppImages`
GitHub Actions workflow builds both `x86_64` and `aarch64` bundles against the
GNOME 51 runtime, alongside the AppImage builds.

The app builds without network access, uses generated Cargo source metadata, and
has no broad host filesystem access. On Wayland it reads the clipboard through GTK
and needs no X11; `--socket=fallback-x11` grants X11 only in X11 sessions. Flatpak
updates are managed by the user's software center or `flatpak update`; the
direct-download `--update` flow is disabled in the sandbox. The app asks Flatpak's
portal to watch for updates, which needs no extra permission, and shows a notification
and a tray menu entry when one is available or waiting for a restart. The update window
can install it through the same portal. Flatpak asks the user for permission the first
time, remembers the answer, and refuses versions that need new permissions; the window
then shows the `flatpak update` command.

The upstream manifest intentionally builds from the current checkout so CI can
test untagged commits. The Flathub manifest builds from a released tag and that
tag's exact commit instead. `packaging/flathub/` keeps a reference copy of it.

### Releasing To Flathub

1. In the release prep commit, add a `<release>` entry with the new version and
   today's date to `packaging/flatpak/com.yanklog.YankLog.metainfo.xml`. Flathub
   validates it from the tag.
2. Push the `v*` tag as usual.
3. Flathub's external data checker runs every few hours. When it finds the tag, it
   opens a pull request in `flathub/com.yanklog.YankLog` that updates `tag` and
   `commit`, and a test build runs on it.
4. If `Cargo.lock` changed since the last release, regenerate
   `generated-sources.json` (see
   [`packaging/flatpak/README.md`](packaging/flatpak/README.md#regenerate-cargo-sources)),
   copy it to `packaging/flathub/`, and push it onto the checker's branch.
   Otherwise the test build fails on a missing crate.
   If the build commands in `packaging/flathub/com.yanklog.YankLog.yml` changed, copy
   them onto the branch too: the checker only updates `tag` and `commit`.
5. Merge the pull request once the test build passes. Flathub publishes the update
   within a few hours.

### Flathub Listing Quality

Flathub reviews the listing by hand against its
[quality guidelines](https://docs.flathub.org/docs/for-app-authors/metainfo-guidelines/quality-guidelines).
The files in `packaging/flatpak/` follow them:

- The name is "Yanklog" in the metainfo and desktop files, because all-lowercase names
  are not accepted. The app itself still shows "yanklog".
- `com.yanklog.YankLog.svg` fills Flathub's icon grid. `assets/logo.svg`, for the AppImage and
  the snap, is the same drawing, so change both together.
- Screenshots show one window on a default GNOME desktop with the shadow GNOME draws,
  no larger than 1000x700 without the shadow, and are not edited afterwards.

### Self-Hosted Repository

As an alternative to Flathub, the project publishes a self-hosted Flatpak
repository to Cloudflare R2 alongside the AppImage releases. The repository lives
at `https://downloads.yanklog.com/linux/flatpak/`.

Users add the repository and install the app directly
(the self-hosted repo is currently unsigned, so `--no-gpg-verify` is required):

```sh
flatpak remote-add --user --if-not-exists yanklog https://downloads.yanklog.com/linux/flatpak/yanklog.flatpakrepo --no-gpg-verify
flatpak install --user yanklog com.yanklog.YankLog
```

Note: `flatpak install <repo-url>` (the single-argument form) is not used here;
older flatpak versions misinterpret the URL as an app name. Adding the remote
first and then installing by app id is the reliable cross-version path.

Updates are delivered by `flatpak update` or the user's software center, just as
with Flathub.

### Publishing a Self-Hosted Release

The `Build AppImages` workflow publishes both AppImages and a self-hosted
Flatpak repository to Cloudflare R2 automatically when a tag (`v*`) is pushed.
It builds both architectures, creates a combined Flatpak repo, and syncs
everything to R2.

Required GitHub secrets and variables:

- `YANKLOG_R2_BUCKET` — R2 bucket name (repository variable)
- `YANKLOG_R2_ENDPOINT` — R2 S3 endpoint URL (repository variable)
- `YANKLOG_R2_ACCESS_KEY_ID` — R2 access key (repository secret)
- `YANKLOG_R2_SECRET_ACCESS_KEY` — R2 secret key (repository secret)
- `CF_API_TOKEN` — Cloudflare API token with R2 Object Read/Write (repository secret)
- `CF_ACCOUNT_ID` — Cloudflare account ID (repository variable)

See [R2 Publishing](#r2-publishing) for wrangler authentication details.

Local publishing:

```sh
./publish-release.sh \
  --version 2.0.0 \
  --x86_64 dist/appimage/yanklog-2.0.0-linux-x86_64.AppImage \
  --aarch64 dist/appimage/yanklog-2.0.0-linux-aarch64.AppImage \
  --flatpak-repo repo/ \
  --release-notes release-notes-2.0.0.txt
```

The `publish-release.sh` script is a wrapper that calls both publishers:

- `publish-web-release.sh` — uploads AppImages, checksums, buildinfo,
  install.sh, uninstall.sh, release notes to R2 (via wrangler);
- `publish-flatpak-release.sh` — syncs the flatpak repo to R2 (via rclone);
- generates and uploads the `yanklog.flatpakrepo` descriptor.

`publish-flatpak-release.sh` (when called directly) signs the repository
(if `--gpg-key` is provided), prunes old refs, generates static deltas,
and uploads to R2 with appropriate cache headers:

- `objects/` — 1 year cache (immutable OSTree objects)
- `deltas/` — 1 day cache (static deltas)
- `refs/` — 1 minute cache (branch refs)
- `summary` / `summary.sig` — no-cache (always fresh, uploaded last for atomicity)

## Snap Store

`snap/snapcraft.yaml` builds a strictly confined snap for `amd64` and `arm64`, using the
`gnome` extension on `core24` and the app's `snap` Cargo feature. The version comes from
`apps/linux/Cargo.toml`.

Build it on Ubuntu, then install the result (`--dangerous` because it is not signed by
the store):

```sh
sudo snap install snapcraft --classic
snapcraft pack
sudo snap install --dangerous ./yanklog_<version>_<arch>.snap
```

The `Build Snap` workflow builds both architectures and keeps them as artifacts. It never
publishes.

### Confinement

- **Clipboard**: the `wayland` and `x11` plugs connect automatically. The app uses X11
  (Xwayland on Wayland desktops) or the compositor's data-control protocol, and falls
  back to reading through GTK, as in the Flatpak.
- **Database key**: kept through the Secret portal, which the `desktop` plug covers. The
  snap does not ask for `password-manager-service`, which the store does not connect
  automatically because it exposes every saved password.
- **Tray icon**: covered by `desktop` and `desktop-legacy`. The icon registers under the
  connection's unique name, because the names `ksni` uses are only partly allowed.
- **Start at login**: the app writes `com.yanklog.app.autostart.desktop` to
  `$SNAP_USER_DATA/.config/autostart`, and snapd starts the app whose `autostart` key
  names that file. The two names must stay the same.
- **Single instance**: the `dbus-yanklog` slot lets GTK own `com.yanklog.YankLog`. The
  store reviews this by hand once.
- **Data**: settings and history live in `~/snap/yanklog/common`, which all revisions
  share, so a refresh does not copy them and a revert does not lose clips.
- **Network**: none. The app's own updater is off; `snap refresh` updates it.

A snap cannot read the history of an AppImage or Flatpak install. Users move it with
Export Backup and Restore Backup.

### First Release

These steps need the publisher's own account:

1. Create an Ubuntu One account, then a Snap Store account at
   <https://snapcraft.io/account>, and accept the developer terms.
2. Run `snapcraft login`, then `snapcraft register yanklog`.
3. Upload both architectures without publishing them:
   `snapcraft upload yanklog_<version>_<arch>.snap`.
4. The upload stops at a manual review of the `dbus-yanklog` slot. If it does not clear
   by itself, ask for it in the store requests category on <https://forum.snapcraft.io>:
   GTK needs to own the app's own ID so that only one instance runs.
5. Release to a test channel with `snapcraft release yanklog <revision> beta`, install it
   with `sudo snap install yanklog --beta`, and check it.
6. Fill in the store listing (screenshots are in `packaging/flatpak/screenshots/`) and
   release the same revisions to `stable`.

For later releases, repeat steps 3, 5 and 6 with the snaps built from the release tag.

## Linux Compatibility

The AppImage release target is:

- Ubuntu 22.04+
- Debian 12+
- Linux Mint 21+
- Fedora 36+
- other distributions with `glibc 2.35` or newer

Ubuntu 18.04 and Ubuntu 20.04 are not supported by the AppImage build because their system glibc is older than the release baseline. AppImages can bundle GTK/libadwaita libraries, but they should not bundle glibc itself.

## Quick Picker Shortcut

Linux desktop environments own global shortcut registration. The app exposes the picker as a command, but users must bind it in their desktop keyboard settings.

The installer writes:

- `~/.local/share/applications/com.yanklog.app.desktop`
- `~/.local/share/applications/com.yanklog.app.quickpick.desktop`

The main desktop entry appears in app launchers as `yanklog` and includes a `Quick Pick` action. The quick-pick desktop entry launches the picker directly and stays hidden from normal app menus. The command shown after install is the safest command to bind because it uses the absolute installed binary path:

```sh
~/.local/bin/yanklog --pick
```

If a custom install directory is used, bind the command printed by the installer instead. In the app, `Settings > Shortcut setup` also shows the resolved command and includes copy/test buttons.
