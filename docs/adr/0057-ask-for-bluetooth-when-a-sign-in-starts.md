# 0057. Ask for Bluetooth when a sign-in starts

- Status: proposed
- Date: 2026-12-05

## Context

Signing in with a passkey on a phone (the QR code flow, called hybrid) or with many security keys goes over Bluetooth. macOS lets tandem use Bluetooth only once the human allows it, and shows its prompt only when tandem asks.

In a build without the passkey entitlement, Chromium runs WebAuthn itself (ADR 0011). Chromium checks the Bluetooth permission but does not ask: Chrome asks through its own WebAuthn dialog, which tandem's Alloy tabs do not have. On 2026-12-05 a signed build on webauthn.io sat on "Connecting" with Bluetooth not asked, and the macOS prompt never showed. Once the human turned Bluetooth on in System Settings, the phone passkey worked at once.

The welcome asks for Bluetooth (ADR 0025), but a human who skips it, or who said no, is stuck with no word why.

CEF has no WebAuthn hook. DevTools' WebAuthn domain replaces the real authenticators with virtual ones, so it cannot watch real requests either.

## Decision

The human's tabs get a small script in every frame, before page scripts run, as the passkey shim and page timing do. It wraps `navigator.credentials.create` and `get`, sends a summary of each `publicKey` request to the browser process, and runs the request unchanged. The summary holds only the request kind, its mediation, its authenticator attachment, its hints and the transports of listed credentials. Never ids, challenges, users or the site.

The engine decides whether the request may reach a phone or a key nearby, erring toward yes, and raises `PageEvent::NearbySignIn`. It is no for passkey autofill, which waits for the human, and for a request only this Mac can answer.

The shell reads Bluetooth through `tandem-access`. Not asked yet, it asks, and macOS shows its prompt. Off in System Settings, it shows a card over the page, once per site until tandem quits, with a button to the Bluetooth pane. A no given in that prompt is not told back. Tabs an agent drives never ask.

Tabs with the passkey bridge do not get the script, since the system sheet reaches phones and keys on its own.

## Consequences

- A phone or security key sign-in no longer hangs silently when Bluetooth was never asked for.
- The script runs in every frame of the human's tabs. It only wraps two functions, so pages see the same results. A page that inspects `navigator.credentials.get` itself sees a wrapped function.
- The macOS prompt can appear while Chromium is already looking for the phone. If the in-flight request does not notice the new permission, the human tries again.
