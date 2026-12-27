# Code signing policy

**Releases are not signed yet.** Vriksh is preparing to ask [SignPath Foundation](https://signpath.org) for free signing of open source projects.
This page says how it is done now and what will be signed. It changes when signing begins.

## How a release is made

1. The version is set in `Cargo.toml` and described in the [changelog](../CHANGELOG.md).
2. The maintainer publishes a release with a tag, such as `v0.25.0`.
3. [GitHub Actions](../.github/workflows/release.yml) takes the code of that tag, runs all tests, and builds `Vriksh.exe` on a clean Windows machine.
   No file from anybody's own PC goes into a release.
4. The program and its SHA-256 checksum are added to the release.

## What will be signed

Only `Vriksh.exe`, built as above. Its file details name the product Vriksh and the version of the release. The agents and other tools that Vriksh can get for you come from their own
makers. They are not part of a release, and are not signed by Vriksh.

## Who does what

| Role | Who |
|---|---|
| Author and reviewer | [Keshav99x](https://github.com/Keshav99x) |
| Approver of each release | [Keshav99x](https://github.com/Keshav99x) |

Changes from others are read by the reviewer before they go in.

## Privacy

What leaves your PC, and when, is in the [privacy page](../PRIVACY.md).

## Check a download yourself

In PowerShell, `Get-FileHash Vriksh.exe` must show the text in `Vriksh.exe.sha256` of the same release.
