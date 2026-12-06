# 0063. A tandem account through WorkOS

- Status: accepted
- Date: 2026-12-06

## Context

tandem needs an account to sync a profile, settings and config across Macs. The same account is the base for shared spaces and, later, a Team tier with SSO, SCIM and audit logs for organisations.

Browsing must never need an account. tandem is a native app, so it cannot hold a client secret. Anything shipped in the bundle can be read.

We looked at CloudKit for personal sync. It ties sync to Apple IDs and gives nothing for organisations, so the Team tier would need a second identity system later.

## Decision

The tandem account is free and optional, and signs in through WorkOS AuthKit.

- tandem is a public client. Sign-in uses the authorization code flow with PKCE (S256). No secret ships in the app.
- AuthKit opens in a tandem tab of its own, in the human's window. tandem is the browser, so signing in never sends the human to another one. The system sheet (`ASWebAuthenticationSession`) was tried first. It opened Safari, because macOS gives the sheet only to a default browser that serves it, and tandem does not yet.
- The redirect is `tandem://auth/callback`. The engine never lets a page open another app with tandem's own scheme. It cancels the navigation and hands the URL to the app, which finishes the sign-in only in the tab that started it, then closes that tab. tandem registers no URL scheme with the system.
- A page in another tab that goes to `tandem://` is ignored. A forged redirect fails the state check, and a stolen code is useless without the PKCE verifier, which never leaves the app.
- Only the refresh token is kept, in the login Keychain, one item per profile. The user and the access token live in memory and come back from one refresh at launch. WorkOS may rotate the refresh token on every refresh, so each new one replaces the old.
- tandem does not check the access token's signature. It reads the expiry and session ID and sends the token on. tandem's own services check it against the WorkOS keys.
- Signing out ends the session at WorkOS when online and forgets the token either way.
- The client ID is public. Builds use the staging client by default, so every build can sign in without a step to forget. A release names the production client through `TANDEM_WORKOS_CLIENT_ID` at build time.
- The account sits behind `TANDEM_ACCOUNT=1` until sign-in, sync and the settings UI are done.
- The account and the sync service are a separate path from telemetry. No account ID, email or name goes into a telemetry event.

`crates/tandem-account` owns the flow: PKCE, the sign-in URL, the redirect, the WorkOS calls, the Keychain and the account state. It has no async and no AppKit.

## Consequences

- One identity system serves personal sync now and organisations later. SSO, SCIM and organisation membership come from the same WorkOS app.
- tandem now needs a small server of its own for sync, which holds the WorkOS API key. The app never does.
- The WorkOS dashboard must list `tandem://auth/callback` as a redirect URI in each environment. Staging does, set 2026-12-06.
- A WorkOS outage stops new sign-ins and refreshes. Browsing is unaffected, and a signed-in profile keeps working offline until it next needs a fresh token.
