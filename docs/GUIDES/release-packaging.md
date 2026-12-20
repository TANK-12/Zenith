# Release packaging and external installers

Every Zenith release channel is declared in `tools/zenith-dev/registry/release.json`
and mirrored by `crates/zenithd/registry/updates.json`. The running updater only
enables public updates when the installed bundle carries a valid, binary-bound
provenance receipt (zenith-release.json) matching its exact delivery channel.

## Channels and provenance receipts

| Channel | Packager | Provenance receipt path | Digest binding |
|---|---|---|---|
| `linux-x86_64` | `bin/zenith-dev release --target linux-x86_64` | zenith-release.json | Raw SHA-256 of bin/zenith-host and bin/zenithd |
| `windows-x86_64` | `bin/zenith-dev release --target windows-x86_64` | zenith-release.json | Raw SHA-256 of zenith.exe and zenithd.exe |
| `windows-x86_64-setup` | External Inno Setup 6.3+ x64 installer | zenith-release.json | Raw SHA-256 of zenith.exe and zenithd.exe |
| `macos-universal` | External macOS `.app` + `.dmg` (and Homebrew cask) | Contents/Resources/zenith-release.json | `macho-code-sha256` of universal Contents/MacOS/zenith and Contents/MacOS/zenithd |

Do not reuse the portable `windows-x86_64` folder inside Windows Setup: its
receipt names `windows-x86_64`, so installed Setup copies would ask for portable
ZIP updates instead of Zenith-Setup-&lt;version&gt;.exe.

## Windows Setup (Inno Setup 6.3+ x64)

1. Build and optionally Authenticode-sign the x64 binaries (zenith-host.exe or
   zenith.exe, zenithd.exe, WebView2Loader.dll) before staging so the receipt
   binds the final shipped executables.
2. Stage the Setup payload directory with target `windows-x86_64-setup`:
   ```sh
   bin/zenith-dev release --stage-target windows-x86_64-setup \
     --bin-dir PATH/TO/WIN64-BINS \
     --stage-dir PATH/TO/STAGE/Zenith
   ```
3. Compile Zenith-Setup-&lt;version&gt;.exe from PATH/TO/STAGE/Zenith using Inno
   Setup 6.3+ with:
   - `AppName=Zenith` and `AppVersion=<version>`
   - `ArchitecturesAllowed=x64compatible`
   - `ArchitecturesInstallIn64BitMode=x64compatible`
   - `CloseApplications=yes` (lets Restart Manager close zenith.exe cleanly)
   - In `[Code]` (`PrepareToInstall`), run `"{app}\zenithd.exe" stop --for-update`
     when `"{app}\zenithd.exe"` exists so any headless background service records
     a bounded `osHandoff` pause marker (keeping zenith-host from respawning it)
     and releases NTFS file locks before Setup overwrites files. During in-app
     updates, zenithd also writes `osHandoff` and shuts itself down cleanly right
     after launching Setup.
4. Optionally Authenticode-sign Zenith-Setup-&lt;version&gt;.exe.
5. Verify the staged tree and the built installer (and register into the
   release manifest when assembling a release):
   ```sh
   bin/zenith-dev release --verify-stage PATH/TO/STAGE/Zenith --target windows-x86_64-setup
   bin/zenith-dev release --verify-asset PATH/TO/Zenith-Setup-<version>.exe --target windows-x86_64-setup
   bin/zenith-dev release --register-asset PATH/TO/Zenith-Setup-<version>.exe --target windows-x86_64-setup --out outputs/release/<version>
   ```

Inno Setup 6 uses a PE32 (`0x14c`) SetupLdr bootstrapper by default. Both
zenith-dev and zenithd validate `windows-x86_64-setup` as `inno-setup-x64`
(CRC-verified `rDlPtS` offset table inside the PE image, exact size or valid
Authenticode bounds, Setup1 and Setup0 block CRCs, and x64-only
`ArchitecturesAllowed` / `ArchitecturesInstallIn64BitMode`), while keeping
application binaries strictly PE32+ (`pe-x86_64`).

## macOS Universal `.app`, signing order and `.dmg`

Because Apple `codesign` seals Contents/Resources/ into
Contents/_CodeSignature/CodeResources and writes the bundle signature into
Contents/MacOS/zenith (`CFBundleExecutable`), `macos-universal` binds its
universal binaries with `macho-code-sha256` (hashing all code/data segments and
non-signature load commands across both `x86_64` and `arm64` slices while
excluding only `LC_CODE_SIGNATURE`). That breaks the circular dependency between
sealing Contents/Resources/zenith-release.json and signing Contents/MacOS/zenith.

Follow this exact order on macOS:

1. Produce universal Mach-O binaries (`x86_64` + `arm64` via `lipo -create`)
   named zenith-host (or zenith) and zenithd, plus optional AppIcon.icns.
2. Stage Zenith.app **before** signing so Contents/Resources/zenith-release.json
   is present before `codesign` seals resources:
   ```sh
   bin/zenith-dev release --stage-target macos-universal \
     --bin-dir PATH/TO/MAC-UNIVERSAL-BINS \
     --stage-dir PATH/TO/STAGE/Zenith.app
   ```
3. Sign inside out (never `--deep` on the outer sign, and never edit
   Contents/Resources/zenith-release.json after signing):
   ```sh
   codesign --force --options runtime --timestamp --sign "$IDENTITY" PATH/TO/STAGE/Zenith.app/Contents/MacOS/zenithd
   codesign --force --options runtime --timestamp --sign "$IDENTITY" PATH/TO/STAGE/Zenith.app
   codesign --verify --deep --strict --verbose=2 PATH/TO/STAGE/Zenith.app
   ```
   When notarising, submit Zenith.app via `xcrun notarytool submit --wait`
   and staple with `xcrun stapler staple PATH/TO/STAGE/Zenith.app`.
4. Verify the signed bundle before building the DMG. When
   Contents/_CodeSignature/CodeResources is present, `--verify-stage` confirms
   that Resources/zenith-release.json is sealed with a matching digest and that
   both universal binaries still match `macho-code-sha256`:
   ```sh
   bin/zenith-dev release --verify-stage PATH/TO/STAGE/Zenith.app --target macos-universal
   ```
5. Build Zenith-&lt;version&gt;-macos-universal.dmg with `hdiutil`, then verify
   and register it:
   ```sh
   bin/zenith-dev release --verify-asset PATH/TO/Zenith-<version>-macos-universal.dmg --target macos-universal
   bin/zenith-dev release --register-asset PATH/TO/Zenith-<version>-macos-universal.dmg --target macos-universal --out outputs/release/<version>
   ```

Homebrew cask installs reuse the same signed Zenith.app from the universal
DMG: once Contents/Resources/zenith-release.json matches the running universal
binaries, zenithd detects Homebrew Caskroom ownership and keeps updates on
`brew upgrade --cask zenith`. A `.app` without a matching receipt stays
ineligible, including under Homebrew.

## Private and source builds

Pass `--channel private --visibility private` (with optional `--manifest-url
https://...`) for private builds. A private channel can never be marked
`public`, and a source checkout or unpackaged binary never gains public update
eligibility.
