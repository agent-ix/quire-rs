# Contributing

Thanks for your interest in contributing to this project.

## Before you open a pull request: sign the CLA

Every contribution requires a signed Contributor License Agreement. Read it
at [`CLA.md`](CLA.md) in this repo before you start writing code.

When you open your first pull request, the CLA Assistant bot will comment
with instructions to sign electronically. Sign once and it's recorded for
future contributions across the org.

## Releasing

No test or check workflow starts on a pull request or a merge. The person who
cuts a release runs these on the local host before tagging:

- `make ci`: the gates.
- `make cargo-audit`: RustSec advisories.
- `make semver-check`: public API changes since the last release tag. A
  reported break needs a version bump that allows it and a `CHANGELOG.md` entry.

## Questions

Open an issue, or find us on [Discord](https://discord.gg/k8DVhuYBR2).
