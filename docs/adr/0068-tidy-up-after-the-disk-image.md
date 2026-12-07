# 0068. tandem moves itself to Applications and ejects its disk image

- Status: proposed
- Date: 2026-12-07

## Context

tandem ships as a disk image (ADR 0016). The human opens it and drags tandem to Applications. Two things go wrong from there.

- If they open tandem straight from the image, it runs from a read-only volume. A quarantined app opened there runs from a hidden translocated copy instead. Either way Sparkle cannot replace it (ADR 0023), and it vanishes when the image is ejected.
- If they copy it and open the copy, macOS leaves the image mounted. A "tandem" drive stays in Finder's sidebar and on the desktop until they eject it by hand. Many never do, and some take it for something tandem installed.

## Decision

Both live in `apps/tandem-shell/src/installer/`. Neither has a flag, because each does nothing unless tandem was installed from a disk image.

Moving to Applications:

- A bundle under `/Volumes`, or one macOS translocated, runs from an image. Then, before the first window opens, tandem asks "Move tandem to Applications?" with "Move to Applications" and "Not now". A background launch never asks.
- On a yes, `ditto` copies the bundle under a hidden name next to the destination, then it is renamed into place, so a failed copy never leaves half an app. `/Applications` comes first, and `~/Applications` when the human cannot write there.
- The copy loses its quarantine attribute. The human already opened this app through Gatekeeper, and a quarantined copy would be translocated again.
- An older tandem at the destination goes to the Trash. An app of that name with another bundle id is left alone and the move stops.
- The run quits without opening a window, and the copy opens once it has exited. A failed move says so and tandem opens from the image as before.
- "Not now" asks again on the next launch from the image.

Ejecting the image:

- At launch, on a thread of its own, a tandem that does not run from an image lists attached disk images with `hdiutil info -plist`. Each one mounted under `/Volumes` that holds an app with tandem's own bundle id is ejected with `hdiutil detach`.
- Only disk images are candidates. An external drive that holds a copy of tandem is never touched.
- The eject is never forced. If something holds a file open on the image, it stays mounted and the next launch tries again.
- The downloaded `.dmg` file stays where it is. It belongs to the human.

## Consequences

Easier:

- However the human installs, they end with tandem in Applications, able to update, and no drive left behind.
- A move followed by the copy's first launch ejects the image too, so one click does both.
- Dev builds carry their own bundle id, so they never eject or replace the everyday app, and the everyday app never touches theirs.

Harder:

- A human who mounts the image on purpose while tandem runs from Applications sees it ejected at tandem's next launch.
- A human who wants to keep running from the image sees the question at every launch from it.
