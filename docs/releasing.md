# Building and releasing Doc4Me

> **Last reviewed** 2026-12-21 · **Last updated** 2026-12-30 · Single-platform releases replace an existing tag and Release; descriptions must be verified against the selected source code.

## Build a chosen commit

The workflows start from `workflow_dispatch`; the artifact build workflows can also be called by
another workflow, irrespective of the caller's event. Pushing code or a tag does not itself start a
build, deployment, or release. The
platform build workflows upload artifacts, the separate Pages workflow publishes the selected Web App
to GitHub Pages, and the [Release](../.github/workflows/release.yml) workflow publishes a GitHub
Release only when someone runs it (see below).

Doc4Me names its builds by the **commit** they were built from, not by a version number. `doc4me --version`, `doc4me-cli --version`, the MCP server's `serverInfo.version`
and the web user agent show the short commit (8 hex digits, `dev` for a local build without
`DOC4ME_BUILD_SHA`), and package files are named `doc4me-<commit>-<platform>-<arch>.<ext>` unless
another **file-name** is chosen (below).

A build may also be given a **version number** in the workflow form's **version** field: `1.2.3` or
`1.2.3-rc.1` (a leading `v` is dropped; major and minor up to 255 and patch up to 65535, the MSI
limits). The workflow checks it and passes it to the build as `DOC4ME_VERSION`
(`crates/engine/src/build_info.rs`): `--version` prints `doc4me 1.2.3 (abcdef12)`, the MCP server and user agent give `1.2.3`, the
installers' numeric version fields below take it, and the artifact holds `VERSION.txt`.

Two fields choose whether, and how, the version number and the commit appear (each defaults to
`commit` in the build workflows; the version choices need a version number, otherwise the run stops):

| Choice | **about**: line under the name in the About dialog | **file-name**: download files |
|---|---|---|
| `commit` | `Commit abcdef12` | `doc4me-abcdef12-windows-x64.msi` |
| `version` | `Version 1.2.3` | `doc4me-1.2.3-windows-x64.msi` |
| `version-commit` | `Version 1.2.3 (abcdef12)` | `doc4me-1.2.3-abcdef12-windows-x64.msi` |
| `none` | nothing | `doc4me-windows-x64.msi` |

File names cover the MSI, portable ZIP (`doc4me-cli-…`), AppImage/zsync, DEB, RPM,
tar.gz and the folders inside the archives. The commit is always
recorded in `SOURCE_COMMIT.txt`, whichever is chosen. The Pages workflow has no download files, so it
has only **about**. A local build without `DOC4ME_BUILD_SHA` shows `development build` for `commit`.

The workflow checks both values and passes them as `DOC4ME_ABOUT` (read by `build_info::about_line`)
and `DOC4ME_FILE_NAME` (read by `packaging/env.sh` and `packaging/windows/package.ps1`, which build
the file names from the commit and `DOC4ME_VERSION`; a local packaging run with a version choice and
no `DOC4ME_VERSION` uses the `Cargo.toml` version).

Older source commits: every build workflow first checks out
[`tools/about_label.py`](../tools/about_label.py) and the interface catalogs from its own revision
and runs it on the selected source. A source that does not read `DOC4ME_ABOUT` gets its About line
replaced by code that reads the same variables (`DOC4ME_ABOUT`, `DOC4ME_VERSION`, `DOC4ME_BUILD_SHA`),
and the strings it uses are added to its catalogs where missing, so the About dialog of a build from
an older commit shows the choice, translated. Newer sources are left unchanged; the run stops if the
dialog code is not recognised (checked against the About code of every era since the first import).
File names of older sources: sources that predate `DOC4ME_FILE_NAME` keep their own names (a warning
says so), and those that know only `commit`/`version` get `version` for `version-commit` and `commit`
for `none`, with a warning. Older sources' `--version` and MCP version are not changed.

Without a version, the numeric fields that installers require keep the `[workspace.package] version` from
`Cargo.toml`: the MSI ProductVersion, the macOS `CFBundleShortVersionString`/`CFBundleVersion`,
the DEB/RPM package version, the AppStream release and the numeric Windows file version. The MSI
records the commit in its summary and in Programs and Features (`ARPCOMMENTS`), and `doc4me.exe`
carries it as its file and product version strings.

1. Open [Actions](https://github.com/veevie55/doc4me/actions) and choose a workflow.
2. Choose **Run workflow**, keeping **Use workflow from: main**. This selects the current workflow
   definition, independently of the source revision to build.
3. Set **ref** to `main` for current code, or a commit SHA (or branch) from this repository, such
   as the commit a published build came from. Optionally type a **version** and choose
   **file-name** and **about** (`commit`, `version`, `version-commit` or `none`).
4. Start the run explicitly. Download its **Artifacts** when it finishes. They are retained for
   14 days and include `SOURCE_COMMIT.txt`, the resolved 40-character source SHA. The same SHA is
   in the run summary and is supplied to the build through `DOC4ME_BUILD_SHA`.

| Workflow | Runner / target | Artifacts |
|---|---|---|
| [Build Windows x86](../.github/workflows/build-windows-x86.yml) | Windows x64; x64-hosted x86 MSVC toolchain | 32-bit x86 MSI, portable ZIP (also runs on compatible 64-bit Windows) |
| [Build Windows x64](../.github/workflows/build-windows-x64.yml) | Windows x64; native x86_64 MSVC | 64-bit MSI, portable ZIP |
| [Build Windows ARM64](../.github/workflows/build-windows-arm64.yml) | Windows x64; cross-compiled to ARM64 MSVC | ARM64 MSI, portable ZIP |
| [Build macOS](../.github/workflows/build-macos.yml) | macOS; Apple Silicon, Intel, or universal | DMG, CLI ZIP |
| [Build Linux](../.github/workflows/build-linux.yml) | Ubuntu 22.04; x86_64, glibc 2.35+ | AppImage and zsync, DEB, RPM, tar.gz |
| [Build Web App](../.github/workflows/build-web.yml) | Linux; wasm32-unknown-unknown | Static site ZIP |

Reusable build callers may set `disable-cache: true` to skip the shared Rust cache. Desktop callers
may pass `google-client-id`, `onedrive-client-id` and the optional `google_client_secret` to embed
their own OAuth configuration; macOS and Windows ARM64 receive the secret only when explicitly
passed. The standalone web ZIP continues to use its own Trust Center configuration, while Pages
uses the separately configured web OAuth client.

### GitHub Pages deployment

[Build Web App on GitHub Pages](../.github/workflows/build-web-pages.yml) builds and deploys the selected
`ref` to [https://veevie55.github.io/doc4me/](https://veevie55.github.io/doc4me/). Start it manually
from **Use workflow from: main**; manual deployments require the workflow definition to run from
`main`. A reusable caller must explicitly set `deploy-pages: true`. It runs the same pinned Trunk build and validates the static output with
`packaging/web/package.sh --skip-build`, records the source SHA in `SOURCE_COMMIT.txt`, and uploads
the site artifact to the `github-pages` environment. A successful deployment replaces the current
Pages site.

The selected revision supplies its own source, lockfile, assets, and packaging scripts; revisions
from before the switch to commit names still name their packages by version.
An older revision must support the selected target and packaging interface. Selecting an old
source revision through **ref** does not run its historical workflow definition.

The Windows x86/x64/ARM64 artifact workflows and the Windows readiness workflow also
check out the pinned [`storytold/craft-fonts`](https://github.com/storytold/craft-fonts) revision
`c1db6d1a8ed772191241c3d185e2104be84d8691`, then run
[`tools/prepare_corpus_fonts.py`](../tools/prepare_corpus_fonts.py). That helper pins Google Fonts
revision `cc39c4c2c304bc368c9b7c311ea2bcc6013299fe`, verifies the OFL Overpass, Noto Sans
Ethiopic, Roboto and Montserrat files by SHA-256. Original Source Sans Pro regular/bold/italic/bold-italic
is pinned separately to official `adobe-fonts/source-sans` revision
`ce77773581f4d454f0fa985c073bb25c721bfcf5`; its upstream license is saved as `OFL.txt`
for the package license collector. The helper adds these files to that checkout's manifest. `CRAFT_FONTS_REQUIRED=1`
requires these build inputs; package scripts copy the upstream OFL notices into the app package.
The same pinned input is used for Windows readiness so the measurement matches those package
builds. Other platform workflows continue to use their regular font inputs.

## Publishing a GitHub Release

### Linux-only and Windows x64-only releases

[Release for Linux](../.github/workflows/Release%20for%20Linux.yml) and
[Release for Windows x64](../.github/workflows/release%20for%20windows%20x64.yml) build from the
workflow revision selected in Actions and publish their platform's packages under `v<version>`.
The Windows workflow publishes an unsigned MSI and portable ZIP. If that tag already exists, it
is force-updated to the build's commit. An existing Release for the tag is deleted and recreated
with the selected platform's files, notes and checksums; **all its previous assets, including
packages for other platforms, are removed**. This also applies if the tag or Release appears
while the build is running. Both workflows share a concurrency group for the same version,
including versions entered with or without the leading `v`.

Replacing a tag and Release is not atomic: permission, tag-protection, immutable-release or
network failures can leave the tag moved or the old Release deleted without a new Release.
Inspect the tag and Release before retrying. The workflow requires the repository variables
`DOC4ME_DESKTOP_GOOGLE_DRIVE_CLIENT_ID` and `DOC4ME_ONEDRIVE_CLIENT_ID`. If release notes are
present, the selected commit's README must also contain a matching non-empty
`## ไฮไลต์ v<version>` section. If the notes file or applicable section is missing or empty, the
workflows publish without release notes and report a notice; other errors still fail the run.

### Multi-platform release

[Release](../.github/workflows/release.yml) tags and publishes a Release. Like every workflow here it
starts only from **Run workflow** (keep **Use workflow from: main**). Its form:

| Field | Meaning |
|---|---|
| **version** | Required. `1.2.3` or `1.2.3-rc.1`, checked as above. The tag is `v<version>`; the run stops if that tag or Release already exists. |
| **ref** | `main` for the latest code (default). With **sign** off, a commit SHA, tag or branch also works. Each build uses the same resolved source commit. With **sign** on, the workflow builds the `main` commit used at dispatch. |
| **windows** | The Windows builds: `x64` (default), `x64, arm64`, `x86`, `x86, x64`, `x86, arm64`, `x86, x64, arm64`, `arm64` or `none`. One choice instead of three boxes, because GitHub allows at most 10 fields in a form. |
| **linux**, **macos**, **web** | Tick the other platform builds (at least one platform overall). macOS builds the universal DMG. |
| **pages** | Build and deploy the Web App to GitHub Pages. Select **web** for a downloadable ZIP in the Release. If **sign** is enabled, Pages waits for the signing jobs, including their credential checks. |
| **file-name** | As in the table above; default `version`. |
| **about** | As in the table above; default `version-commit`. |
| **google-drive-client-id-source** | `input`, `repository-variable` (`DOC4ME_DESKTOP_GOOGLE_DRIVE_CLIENT_ID`), or `none`. `none` keeps the Google Drive client ID field and setup link visible in Trust Center. |
| **google-drive-client-id** | Public Google Desktop app client ID, used when the source is `input`. |
| **onedrive-client-id-source** | `input`, `repository-variable` (`DOC4ME_ONEDRIVE_CLIENT_ID`), or `none`. `none` keeps the OneDrive client ID field and setup link visible in Trust Center. |
| **onedrive-client-id** | Public Microsoft client ID, used when the source is `input`. |
| **sign** | Sign selected Windows and macOS packages where credentials are configured. Defaults to off. To enable it, choose **Use workflow from: main**, enter `main` under **ref**, and select at least one Windows or macOS build. |

A version with a pre-release part (`1.2.0-rc.1`, the text after `-`) is published as a **pre-release**;
a plain `1.2.0` becomes the latest release (semantic versioning, instead of a separate field).

The run calls the chosen platform workflows above (`workflow_call`) with the resolved SHA, version,
file-name and About choices, and selected public OAuth client IDs. A supplied or selected ID is
embedded in each desktop build and hides that provider's ID field and setup link in Trust Center;
select `none` to leave its field and setup link available.

If configured, the repository Actions secret `DOC4ME_DESKTOP_GOOGLE_DRIVE_CLIENT_SECRET` is passed
to desktop builds for Google's token exchange. Google documents this secret as optional, but some
token endpoint responses require it. A Desktop app secret is public and extractable from the
distributed binary; never use a Web application client secret here.

Leave **sign** off to publish unsigned Windows packages and ad-hoc signed macOS packages without
notarization. With **sign** on, a platform with missing required credentials uses those same build
artifacts. The Actions run and Release notes identify which platform was skipped. The workflow
still signs the other selected platform when its credentials are configured.

When the chosen builds, requested signing jobs and requested Pages deployment succeed, the `publish`
job (the only job with `contents: write`) checks that each release artifact's `SOURCE_COMMIT.txt`
and `VERSION.txt` match, refuses two builds producing the same
file name, adds `SHA256SUMS.txt` and `SOURCE_COMMIT.txt`, writes notes with
[`tools/release_notes.py`](../tools/release_notes.py) from that commit's `docs/RELEASE_NOTES.md`,
and creates the tag on the resolved commit together with the Release. The Release contains only
the current release's notes; earlier versions are not copied into it. For every release, inspect the
code at the exact source commit selected for the build and compare it with the previous release.
Write and verify the release description from those code changes; do not rely only on existing notes,
PR titles, or issue descriptions. Ensure `[Unreleased]` describes the user-visible changes actually
present in that source commit, and remove stale or unsupported entries. The workflow fails rather
than publishing an empty notes section. A failed build or signing job blocks the GitHub Release and
its tag. Notes that exceed GitHub's 125,000-byte limit are shortened with a link to the full section.

Before running it:

1. Run `cargo xtask ci`, the normally ignored interface audit
   (`cargo test -p doc4me-ui-egui i18n -- --include-ignored`), and `cargo audit`; push the source.
2. Resolve and inspect the exact source commit that will be built. Review its implementation and
   tests against the previous release, then write `[Unreleased]` in `docs/RELEASE_NOTES.md` from
   verified, user-visible changes and fixes in that code; exclude intentions, unmerged work, and
   unsupported claims. Add a matching `## ไฮไลต์ v<version>` section to `README.md` based on the
   same review and source commit. The Release workflow checks that the README section exists and
   contains at least one bullet before publishing; keep existing version sections and historical
   release notes unchanged. The workflow uses the release notes entries for this release only.
   A section headed with the version being released (`## [1.2.6-rc.4] - 2026-12-30`) is used first.

For a manual release, follow the same source-code review and description checks. Run the platform
workflows with the same **ref**, **version**, **file-name** and **about**, then publish their
Artifacts with notes from `tools/release_notes.py`, passing `--version <version>` and
`--readme README.md` so the highlights check also applies.

`cargo xtask version` remains for the numeric installer fields of builds without a version; change it
only when installers must see a higher number.

### Code signing credentials

1. In **Settings → Environments**, create `release-signing`. Add required reviewers and restrict
   deployments to the `main` branch. Store the credentials below as secrets in that environment
   for the targets you plan to sign.
2. Run **Release** from `main` with **ref** set to `main`, choose Windows or macOS, and enable
   **sign**. The prepare job's summary identifies the source commit for review.
3. Approve the `release-signing` jobs after checking the source commit. The jobs run on fresh
   runners, using packaging helpers from the workflow revision. They check the source commit and
   version of the downloaded build artifacts and process them as data. The source build jobs run
   without signing credentials or the shared Rust cache. The Release's `SHA256SUMS.txt` covers the
   files actually published.

If a required secret is missing, the platform's signing job reports the skip after gaining access
to the environment. If configured credentials are rejected, signature checks fail, or Apple rejects
notarization, the workflow stops before publishing. The completed build artifacts remain available
under the Actions run.

**Windows x86, x64 and ARM64.** Use one of these signing providers.

- A trusted Authenticode signing certificate and private key exported as a PFX. Set
  `WINDOWS_CERTIFICATE` to the base64-encoded PFX and `WINDOWS_CERTIFICATE_PASSWORD` to its password.
- Microsoft Artifact Signing (formerly Trusted Signing). Provide `AZURE_TENANT_ID`,
  `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`, `AZURE_SIGNING_ENDPOINT`, `AZURE_SIGNING_ACCOUNT`, and
  `AZURE_CERT_PROFILE`. Grant the application identity permission to sign with the selected
  public trust certificate profile.

The signing job applies timestamped Authenticode signatures to `doc4me.exe` and `doc4me-cli.exe`,
includes the signed executables in the MSI and portable ZIP, and signs the MSI itself. On Windows,
you can run `Get-AuthenticodeSignature` on the MSI and on the extracted executables to check their
publisher and signature status.

**macOS.** Set `APPLE_CERTIFICATE` to a base64-encoded Developer ID Application `.p12` that includes
the private key, and set `APPLE_CERTIFICATE_PASSWORD` to its password. Provide the Apple Account
`APPLE_ID`, its app-specific `APPLE_PASSWORD`, and the Developer Program `APPLE_TEAM_ID` for
notarization. The runner generates a password for the temporary signing keychain unless you set
`KEYCHAIN_PASSWORD`.

The signing job signs the app and CLI with the Developer ID identity, notarizes the DMG and CLI ZIP,
and staples the notarization ticket to the DMG. On macOS, `xcrun stapler validate <file.dmg>` checks
the DMG ticket and `codesign --verify --strict <path-to-doc4me-cli>` checks the extracted CLI signature.

## Readiness and local packaging

[Readiness (Windows)](../.github/workflows/readiness-windows.yml) remains a separate manual
check. It checks out current `main` and commits `docs/readiness.md` with the source SHA in its
report. It does not start after a push, tag, or another workflow. Starting a platform build does not start readiness checks.

Local packaging commands are unchanged:

```sh
# On the matching host, with that platform's build tools installed:
pwsh packaging/windows/package.ps1 -Arch x64
pwsh packaging/windows/package.ps1 -Arch x86
pwsh packaging/windows/package.ps1 -Arch arm64
packaging/macos/package.sh --arch universal
packaging/linux/package.sh
packaging/web/package.sh
```

The MSI's `UpgradeCode` upgrades earlier Doc4Me installations and does not touch WordCraft.
Bundled font licences and notices accompany the packages. Release download links in the READMEs
remain the owner's chosen upstream URLs.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-30 | minor | Release descriptions also come from a section headed with the released version. |
| 2026-12-21 | minor | Added the Windows x64-only Release workflow and its unsigned packages and replacement behavior. |
| 2026-12-21 | minor | Documented Linux-only Release tag and Release replacement, asset deletion, and non-atomic failure recovery. |
| 2026-12-11 | minor | Require release descriptions and README highlights to be verified against the exact source code being released. |
| 2026-11-25 | minor | Documented publication with missing signing credentials and reporting for each platform. |
| 2026-11-25 | minor | Documented the manual Release signing option, environment setup and signature verification. |
| 2026-11-25 | minor | Added x86 and GitHub Pages to the Release options. Documented Windows/macOS signing inputs and a protected, artifact-only signing design; build jobs do not receive signing secrets while source code from the selected ref runs. |
| 2026-11-17 | minor | Build, Pages and Release workflows take an **about** choice and a wider **file-name** choice (commit, version, version-commit, none) to show or hide the version and the commit; the Release form's three Windows boxes became one **windows** choice (10-field limit). |
| 2026-11-17 | minor | The About dialog follows the file-name choice (version, or commit; the Pages workflow: the version if typed), also when an older commit is built: the build workflows patch its About line with `tools/about_label.py`. |
| 2026-11-17 | minor | Build workflows take an optional version number (About, `--version`, installer fields) and a **file-name** choice (download files named by commit or by version); a manual Release workflow tags `v<version>` and publishes a Release from `main` or a chosen commit with the ticked platforms (pre-release when the version has a pre-release part). |
| 2026-11-16 | minor | Builds are named by commit instead of a version number (`--version`, MCP, user agent, package file names; the About dialog shows neither); Releases are published by hand; removed the deleted x64 installer and ARM64 readiness workflows from this page. |
| 2026-11-15 | minor | Windows packages and readiness use a shared pinned OFL font set; the preparation script verifies Google Fonts hashes for Overpass and Noto Sans Ethiopic before embedding and packaging licences. |
| 2026-11-15 | minor | Added manual Windows x86 and x64 artifact workflows; both build MSI and portable ZIP from a selected ref and include source commit provenance. x86 uses the x64-hosted x86 MSVC toolchain. Neither workflow publishes a Release. |
| 2026-11-15 | minor | Added a manual GitHub Pages workflow for the Web App. It builds a selected ref with pinned Trunk, validates the static package, and deploys only from the main workflow definition to the `github-pages` environment. |
| 2026-11-12 | minor | Five independent manual build workflows with selected source refs, commit provenance and artifacts; removed automatic tag triggers from the existing workflows; documented explicit x64 releases and platform limits. |
