# Contributing

tandem is built by one person, in spare time, for fun. Thank you for taking a look.

## What to expect

- Replies to issues and pull requests can be slow. Days or weeks is normal.
- A pull request may wait a while, or not be merged at all. That is not a judgment of the work. Reviewing takes time, and the browser has a clear direction.
- There is no roadmap or release schedule to promise against.

## Be kind

Everyone here follows the [code of conduct](CODE_OF_CONDUCT.md).

## Before you start

- Bug reports are the most useful thing you can send. Say what you did, what you expected and what happened, with your macOS version and tandem version.
- For anything bigger than a small fix, open an issue first and wait for a reply. That way nobody spends a weekend on something that will not land.
- Keep pull requests small and about one thing.

## How the code works

Read [AGENTS.md](AGENTS.md) and [docs/architecture.md](docs/architecture.md) first. They hold the conventions for layout, errors, tests and style. AGENTS.md is written for coding agents, and it is the same guide for people. Changes to the interface or copy follow [docs/brand.md](docs/brand.md). [docs/setup.md](docs/setup.md) gets a new Mac building.

Run `just ci` before you open a pull request. It runs fmt, clippy and tests on the crates your branch can affect. Some docs and recipes describe the maintainer's own machine, such as the CEF build disk, release signing and the benchmarks against other browsers. You don't need those to contribute.

## License of contributions

By sending a contribution, you agree it is licensed under the [Apache License 2.0](LICENSE), as section 5 of that license says. The tandem name and brand are covered separately in [TRADEMARK.md](TRADEMARK.md).

## Security

Please do not report security problems in a public issue. Use GitHub's private vulnerability reporting on this repository instead. [SECURITY.md](SECURITY.md) says what is in scope.
