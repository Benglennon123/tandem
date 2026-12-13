# Architecture decision records

One file per decision, numbered in order. Copy `template.md` to start a new one.

Records are not edited once accepted. A later record supersedes an earlier one instead.

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-two-engines-behind-one-broker.md) | Two engines behind one broker | Superseded by 0026 |
| [0002](0002-cef-rs-for-the-visible-shell.md) | cef-rs for the visible shell | Accepted |
| [0003](0003-cookie-store-and-persistence.md) | Cookie store and persistence | Superseded by 0026 |
| [0004](0004-native-appkit-chrome-through-objc2.md) | Native AppKit chrome through objc2 | Accepted |
| [0005](0005-one-app-hosts-the-mcp-server.md) | One app hosts the MCP server | Proposed |
| [0006](0006-script-popups-in-native-windows.md) | Script popups in native windows | Proposed |
| [0007](0007-session-restore-drops-agent-tabs.md) | Session restore drops agent tabs | Proposed |
| [0008](0008-page-prompts-pause-the-agent.md) | Page prompts are drawn by tandem and pause the agent | Proposed |
| [0009](0009-pinned-tabs-are-the-bookmarks.md) | Pinned tabs are the bookmarks, history lives in SQLite | Proposed |
| [0010](0010-windows-and-private-windows.md) | Windows and private windows | Proposed |
| [0011](0011-passwords-and-passkeys-through-the-system-manager.md) | Passwords and passkeys through the system manager | Proposed |
| [0012](0012-pinned-tabs-keep-their-page-and-unload-on-close.md) | Pinned tabs keep their page and unload on close | Proposed |
| [0013](0013-essentials-and-folders.md) | Essentials and folders | Proposed |
| [0014](0014-browsers-arrive-after-their-tab.md) | Browsers arrive after their tab | Proposed |
| [0015](0015-imports-land-in-history.md) | Imports land in history | Proposed |
| [0016](0016-dev-build-icon-and-dmg-packaging.md) | Dev builds have their own icon, releases ship as a disk image | Accepted |
| [0017](0017-shift-click-opens-a-glance.md) | Shift-click opens a Glance | Proposed |
| [0018](0018-space-profiles.md) | Space profiles | Proposed |
| [0019](0019-chrome-logins-move-to-passwords-during-setup.md) | Chrome logins move to the Passwords app during setup | Proposed |
| [0020](0020-settings-open-in-the-page.md) | Settings open in the page | Accepted |
| [0021](0021-telemetry-you-can-read-and-turn-off.md) | Telemetry you can read and turn off | Proposed |
| [0022](0022-code-mode-next-to-mcp-tools.md) | Code mode next to the MCP tools | Superseded by 0031 |
| [0023](0023-releases-update-themselves-through-sparkle.md) | Releases update themselves through Sparkle | Accepted |
| [0024](0024-launch-without-system-extras.md) | Launch without the code-sign clone or AppKit restoration | Proposed |
| [0025](0025-ask-for-macos-permissions-during-setup.md) | Ask for macOS permissions during setup | Accepted |
| [0026](0026-chromium-only.md) | Chromium only, no light engine or escalation | Accepted |
| [0027](0027-agent-actions-and-snapshots-on-chromium.md) | Agent actions and snapshots on Chromium | Proposed |
| [0028](0028-agents-take-the-humans-tabs.md) | Agents take the human's tabs | Proposed |
| [0029](0029-recipes-replay-a-task-without-the-model.md) | Recipes replay a task without the model | Proposed |
| [0030](0030-cef-stays-with-our-own-codec-build.md) | CEF stays, with our own codec build | Proposed. Licensing superseded by 0060 |
| [0031](0031-code-mode-is-the-only-way-in.md) | Code mode is the only way in | Accepted |
| [0032](0032-page-fullscreen-stays-on-its-space.md) | Page fullscreen stays on its Space | Proposed |
| [0033](0033-agent-tabs-show-their-trail.md) | Agent tabs show their trail | Proposed |
| [0034](0034-agent-tabs-keep-a-replay.md) | Agent tabs keep a replay | Proposed |
| [0035](0035-agent-panel-and-marks.md) | The agent panel, and agents' marks | Accepted |
| [0036](0036-bundle-id.md) | The bundle id is com.tandem-browser.tandem | Accepted |
| [0037](0037-agents-ask-before-what-cannot-be-undone.md) | Agents ask before what cannot be undone | Proposed |
| [0038](0038-one-feature-set-per-dependency.md) | One feature set per dependency | Accepted |
| [0039](0039-line-tables-only-incremental-stays-on.md) | Line tables only for our crates, incremental stays on | Accepted |
| [0040](0040-agent-tabs-stay-open-when-the-agent-is-done.md) | Agent tabs stay open when the agent is done | Proposed |
| [0041](0041-scripts-say-what-they-did.md) | Scripts say what they did | Proposed |
| [0042](0042-link-the-cef-framework-at-launch.md) | Link the CEF framework at launch | Accepted |
| [0043](0043-picture-in-picture-in-our-own-window.md) | Picture in picture in our own window | Proposed |
| [0044](0044-links-from-other-apps-open-in-a-quick-window.md) | Links from other apps open in a quick window | Proposed |
| [0045](0045-folders-in-the-tab-list.md) | Folders in the tab list | Proposed |
| [0046](0046-saved-passwords-through-extensions.md) | Saved passwords through extensions | Proposed |
| [0047](0047-extensions-run-in-alloy-tabs.md) | Extensions run in our Alloy tabs, not in Chrome style | Proposed |
| [0048](0048-built-in-ad-and-tracker-blocking.md) | Built-in ad and tracker blocking with adblock-rust | Proposed |
| [0049](0049-web-panels.md) | Web panels | Proposed |
| [0050](0050-agents-page.md) | The agents page | Accepted |
| [0051](0051-site-rules-for-agents.md) | Site rules for agents | Proposed |
| [0052](0052-tailors-fit-a-site-to-you.md) | Tailors fit a site to the way you use it | Proposed |
| [0053](0053-hardened-runtime-entitlements-per-process.md) | Hardened runtime entitlements per process | Accepted |
| [0054](0054-load-ahead-from-the-command-bar.md) | Load ahead from the command bar | Proposed |
| [0055](0055-the-humans-stuff-survives-any-exit.md) | The human's stuff survives any exit | Accepted |
| [0056](0056-one-list-of-flags.md) | One list of flags | Proposed |
| [0057](0057-ask-for-bluetooth-when-a-sign-in-starts.md) | Ask for Bluetooth when a sign-in starts | Proposed |
| [0058](0058-agents-read-a-tabs-console-and-requests.md) | Agents read a tab's console and requests | Proposed |
| [0059](0059-approvals-ask-in-the-agent-panel.md) | Approvals ask in the agent panel | Proposed |
| [0060](0060-h264-and-aac-through-macos.md) | H.264 and AAC through macOS | Accepted |
| [0061](0061-last-frame-on-for-everyone.md) | Last frame on for everyone | Proposed |
| [0062](0062-link-ahead-for-everyone.md) | Link ahead for everyone | Accepted |
| [0064](0064-prerender-links-on-hover.md) | Prerender links on hover | Accepted |
| [0065](0065-agents-wait-for-the-humans-answer.md) | Agents wait for the human's answer | Proposed |
| [0066](0066-the-human-opens-chrome-pages.md) | The human opens chrome pages | Proposed |
| [0067](0067-screen-sharing-through-the-macos-picker.md) | Screen sharing through the macOS picker, and calls in picture in picture | Proposed |
| [0068](0068-tidy-up-after-the-disk-image.md) | tandem moves itself to Applications and ejects its disk image | Proposed |
| [0069](0069-an-update-ready-says-so.md) | An update that is ready says so | Proposed |
| [0070](0070-sidebar-rows-load-ahead-on-hover.md) | Sidebar rows load ahead on hover | Accepted |
| [0071](0071-pages-that-route-their-own-links-load-nothing-ahead.md) | Pages that route their own links load nothing ahead | Accepted |
| [0072](0072-seen-frames-are-kept-on-disk.md) | Seen frames are kept on disk | Proposed |
| [0073](0073-import-and-fill-saved-passwords.md) | Import and fill saved passwords with Chromium's password manager | Accepted |
| [0074](0074-calls-float-in-their-own-window.md) | Calls float in their own window | Proposed |
| [0075](0075-chromiums-sandbox-is-on.md) | Chromium's sandbox is on | Accepted |
| [0076](0076-a-passwords-page.md) | A passwords page in Settings | Accepted |
| [0077](0077-searches-the-engine-suggested-load-ahead.md) | Searches the engine suggested load ahead | Accepted |
| [0078](0078-settings-as-cards-in-fewer-panes.md) | Settings as cards in fewer panes | Accepted |
| [0080](0080-developer-tools-dock-in-the-tab.md) | Developer tools dock in the tab | Proposed |
| [0081](0081-pages-move-into-the-next-one.md) | Pages move into the next one | Accepted |
