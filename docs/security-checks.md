# Security checks

The security suite looks for known holes in what tandem ships and how it is built. It runs in `.github/workflows/security.yml` on every pull request and push to main, and every night at 04:00 UTC. The checks run side by side, the suite takes about 15 seconds, and none of them builds the app.

New advisories and CEF releases land on code that has not changed. So a pull request or push runs a check only when the files it reads change, as the cargo-deny and RustSec docs recommend. `scripts/check/security-changes.sh` decides which. The secrets check always runs. The nightly run checks everything, and a failure opens an issue titled "Nightly security check failed", or comments on the open one. Close the issue once the fix is merged.

Run it locally with `just security`. It needs `uv`, `gitleaks` and `pnpm`.

## What it checks

| Check | Tool | Fails when |
| --- | --- | --- |
| Rust dependencies | `cargo deny check advisories sources` | A crate has a RustSec advisory, is yanked, or comes from somewhere other than crates.io. Runs when a `Cargo.toml`, `Cargo.lock` or `deny.toml` changes. |
| Workflows | `zizmor` | A GitHub workflow can be injected into, leaks a credential, or uses an action with a known flaw. Runs when a workflow changes. |
| Secrets | `gitleaks` | A secret is anywhere in the git history, even one committed and then deleted. A pull request or push scans the history its commit reaches. The nightly run scans every branch. `just ci` scans the commits a branch adds. |
| Website packages | `pnpm audit` | A package in `site/pnpm-lock.yaml` has a moderate or worse advisory. Runs when the site's packages change. |
| Chromium | `scripts/check/chromium-fresh.sh` | A newer stable CEF than the one tandem pins is out for macOS on Apple silicon. Runs when `Cargo.lock` changes, where the pin lives. |

The Chromium check matters most. Chromium is most of what tandem ships, and each CEF release carries its security fixes. The check also warns, without failing, when Chrome stable is a major version ahead of the newest CEF. Those fixes reach tandem once CEF ships them.

## The sandbox

`just sandbox-check` is not part of the suite, since it runs the built app. It asks macOS whether each running helper is sandboxed, and tries from inside each one to read a file, make one, connect and run a program. `just release` runs it on the signed app and stops if a helper that should be sandboxed is not. Run it after a CEF bump and after any change to the helper, the bundle or signing. See [ADR 0075](adr/0075-chromiums-sandbox-is-on.md).

## Alongside it

- Dependabot opens weekly update pull requests for crates, actions and the site's packages, and a security update as soon as an advisory lands.
- GitHub secret scanning with push protection blocks known provider keys at push time.

## When a check fails

A failed check shows on the pull request. GitHub emails a failed nightly run. Fix the cause rather than silence it.

- An advisory: update the crate or package. If no fix exists and tandem is not affected, ignore it in `deny.toml` with its id and a reason.
- A false positive from gitleaks: add the path to `.gitleaks.toml` only when that file can never hold one of tandem's secrets. For a known public value, such as an example from a spec, allow the value itself with a `regexes` entry, which survives a rebase. For a single finding in a file that could hold a secret, such as a test fixture, add its fingerprint to `.gitleaksignore`. A real secret must be revoked first, since the history is public.
- CEF behind: bump CEF together with the codec build, see `docs/cef-codecs.md`.
