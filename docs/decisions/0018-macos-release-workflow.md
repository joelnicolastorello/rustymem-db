# 0018 macOS archives built by their own workflow, with a local fallback

GitHub's macOS runners were often unavailable for this repository in December 2026: jobs waited
in the queue until they were cancelled, which held the whole release workflow up. 0.4.0 therefore
moved the macOS build to the maintainer's Mac (`scripts/release-macos.sh`), but archives built
there cannot carry GitHub's signed build provenance (`actions/attest-build-provenance` attests
only what a workflow built).

From 0.5.0 `release-macos.yml` builds both macOS archives on one `macos-latest` runner (Apple
silicon, with the Intel target cross-compiled), attests them with the same pinned action as
`release.yml` and uploads them to the release, which it waits for. It runs apart from
`release.yml`, so a run that waits for a macOS runner holds nothing else up. It never replaces an
archive already in the release.

When no macOS runner comes, `scripts/release-macos.sh` is the fallback: it skips archives already
in the release, cancels the waiting run of the workflow for the tag (or it would upload other
archives later) and uploads what is missing. Archives built that way carry the checksum only, and
the README says so: `gh attestation verify` fails for them.

A self-hosted runner on the maintainer's Mac was rejected: on a public repository a pull request
could run code on it.
