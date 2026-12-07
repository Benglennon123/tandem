# Release notes

Each release has its notes in `docs/release-notes/<version>.md`. They show in the update window tandem opens, in the appcast and on the GitHub release.

## Steps

1. Run `just release-notes 0.2.0`. It drafts `docs/release-notes/0.2.0.md` from the pull requests merged since the last tag.
2. Rewrite the draft for people who use tandem, then delete its first line, the draft marker.
3. Commit it to `main` through a pull request, like any change.
4. Run `just release 0.2.0`, then `just publish 0.2.0`.

`just release` refuses a real release with no notes, or with notes that still hold the draft marker. `--unsigned` and `--try` builds don't need them.

## Writing them

Sparkle shows the file as Markdown. Keep to a short list, with a heading only when a release is big.

- Say what changed for the person using tandem, not how it was built. "Tabs open faster" beats "Load-ahead on hover".
- Leave out changes nobody using tandem would notice, such as tests, benchmarks, CI and dependency bumps. Keep security fixes.
- Sentence case, short and calm. No exclamation marks, no emoji. See the copy rules in `docs/brand.md`.
- The wordmark is always lowercase `tandem`.

## After a release

The appcast carries the notes inside it, so they are fixed once a release is out. Fix a mistake in the next release's notes. The GitHub release text can still be edited on GitHub.
