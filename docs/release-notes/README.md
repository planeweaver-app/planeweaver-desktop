# Release notes

One file per release tag, named exactly after the tag:

    docs/release-notes/v0.1.0-rc.1.md

`release.yml` reads `docs/release-notes/<tag>.md` and fails the publish job
when it is missing. The file is the GitHub release body, so it is written
before the tag is pushed, not by the workflow. A rerun reads the file again:
editing the notes in a PR and re-running updates the same release.

The tag names the release (`v0.1.0-rc.1`). The binary keeps the version in
`Cargo.toml` (`0.1.0`), and `planeweaver --version`, Settings → About and the
packaging metadata report that same value.
