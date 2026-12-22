# Versions and releases

IPTrail follows the same versioning and release convention as every Akulav desktop app (Fast Disk Eraser, Fast File Recovery, Akulav Tracker, Hyve, IPTrail, SeePass, Akulav Launcher, Lumen and Tsukimi). The web apps share it too; they just publish no program files.

## Versions

- **[Semantic versioning](https://semver.org/)**: `MAJOR.MINOR.PATCH`. Breaking change (files, settings or command line that no longer work as before) → major; new feature → minor; fix → patch. Plain `X.Y.Z`: no pre-release suffixes.
- **One version file**, the source of truth: `version` in `Cargo.toml` (`Cargo.lock` carries it too). The window footer, `--version`, the Windows file properties and the setup all come from it.
- **`CHANGELOG.md`** in the [Keep a Changelog](https://keepachangelog.com/) layout. Work in progress goes under `## [Unreleased]`; a release turns it into `## [X.Y.Z] - YYYY-MM-DD`, with `### Added`, `### Changed`, `### Fixed`, `### Removed` or `### Security` subsections. The newest release is always at the top.
- **The release commit** is titled `vX.Y.Z: <what changed, in a few words>` and tagged **`vX.Y.Z`**.

History: the C# IPLogger reached 2.5.1, so the Rust rewrite started at **3.0.0**. A major version means removed command-line flags or settings and history files that no longer read as before.

## Releasing

1. Bump the version file and move the `[Unreleased]` notes under a new `## [X.Y.Z] - YYYY-MM-DD` heading.
2. Check locally: `bash .github/scripts/version.sh` prints the version, or says what disagrees.
3. Commit as `vX.Y.Z: …`, tag `vX.Y.Z`, push the commit and the tag.

A push to `main` only runs the checks; **the tag is what publishes**. Pushing it runs [`.github/workflows/release.yml`](../.github/workflows/release.yml):

1. [`ci.yml`](../.github/workflows/ci.yml) runs again as a reusable workflow: the checks, then the builds, which leave the release files as artifacts;
2. `version.sh vX.Y.Z` checks that the tag equals the version file and that `CHANGELOG.md` has that version's section, which becomes the release notes;
3. the two builds get their release names (below);
4. **`iptrail-X.Y.Z-SHA256SUMS.txt`** is made: the SHA-256 of every release file and of GitHub's two source archives (`iptrail-X.Y.Z.zip`, `iptrail-X.Y.Z.tar.gz`), downloaded exactly as the release page serves them;
5. `gh release create` publishes "IPTrail vX.Y.Z" with the files, the checksums and a downloads list in the notes. GitHub attaches **Source code (zip)** and **Source code (tar.gz)** itself.

### Release files

One file per system, the same file installs and updates:

| File | System |
|---|---|
| `iptrail-X.Y.Z-windows-x64-setup.exe` | Windows x64: Inno Setup, installs `IPTrail.exe` and `iptrail-cli.exe`, and updates |
| `iptrail-X.Y.Z-linux-x64` | Linux x64: the program, installs itself |
| `iptrail-X.Y.Z-SHA256SUMS.txt` | SHA-256 of each file above and of the source archives |

**These names are API**: installed copies download their file by name and refuse it unless it matches its line in the checksums file. Never rename them.

The pattern is `<repo>-X.Y.Z-<system>` in every Akulav repository. Up to 4.1.1 the files were called `IPTrail-setup.exe`, `IPTrail-linux-x64` and `SHA256SUMS.txt`, and those copies still look for these names, so `release.yml` publishes them too while its `OLD_NAMES` is `"true"`. Once it is `"false"`, a copy older than 4.2.0 has to be updated by hand.

## Checking a download

```bash
sha256sum -c iptrail-X.Y.Z-SHA256SUMS.txt --ignore-missing
```

(On Windows: `Get-FileHash <file> -Algorithm SHA256` and compare with the line in the file.)

## CI

[`ci.yml`](../.github/workflows/ci.yml) runs on every push to `main` and every pull request:

- **Version**: the same in every Akulav repository, `bash .github/scripts/version.sh`.
- **Format & Clippy**: `cargo fmt --check` and Clippy with `-D warnings`.
- **Windows x64** and **Linux x64**: tests (`--locked`) and the release build; on Windows also the setup.
