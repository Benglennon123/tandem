# Security

tandem is built by one person, in spare time. Security reports are welcome and taken seriously.

## Reporting a problem

Please do not report a security problem in a public issue. Use GitHub's private vulnerability reporting on this repository instead: the Security tab, then "Report a vulnerability".

Say what you found, how to reproduce it, and which tandem version and macOS version you used. A reply can take a few days.

## In scope

- The tandem app for macOS, including its agent tabs and site permissions.
- The MCP server and the `tandem-mcp` bridge that agents connect through.
- The update feed and how the app checks, downloads and installs updates.
- The site at `tandem-browser.com`.

Bugs in Chromium itself belong upstream with the Chromium project. If tandem ships a Chromium version with a known fix missing, that is in scope here.

## No bounty

There is no bug bounty. Reports are credited in the fix if you would like that.
