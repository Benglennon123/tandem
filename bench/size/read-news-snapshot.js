// task: read-news
// The first look at a news story with ad frames, an ad image and sponsored slots.
// Built-in blocking (ADR 0045) cancels the ad frames and image and hides the slots.
// EasyList turns generic hiding off on 127.0.0.1 and localhost, so the page loads on
// news.localhost, which Chromium sends to the same loopback server.
const tab = tandem.openTab();
tandem.navigate(tab, params.url.replace("://127.0.0.1:", "://news.localhost:"));
return { tab, text: tandem.snapshot(tab).text };
