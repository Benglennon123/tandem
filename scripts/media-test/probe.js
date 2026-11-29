// Evaluated in a real site's page by run.mjs. Finds its media elements, including
// in open shadow roots, plays them muted, and reports whether any of them decoded.
// A site passes when one element shows decoded video, or plays audio, with no
// error and no "not supported" message. Smooth playback is not required: that
// depends on the site's streaming, not on tandem's codecs.
(async () => {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const frames = (el) => (el.getVideoPlaybackQuality ? el.getVideoPlaybackQuality().totalVideoFrames : 0);
  // Some players only load once scrolled into view.
  window.scrollTo(0, 600);
  await sleep(2500);
  const els = [];
  const walk = (root) => {
    for (const el of root.querySelectorAll('*')) {
      if (el.tagName === 'VIDEO' || el.tagName === 'AUDIO') els.push(el);
      if (el.shadowRoot) walk(el.shadowRoot);
    }
  };
  walk(document);
  // Some players load their video only once their own play button is clicked.
  if (!els.some((el) => !el.paused)) {
    const button = document.querySelector('.ytp-large-play-button, [aria-label^="Play" i], button[title^="Play" i]');
    if (button) {
      button.click();
      await sleep(3000);
    }
  }
  for (const el of els) el.muted = true;
  await Promise.race([Promise.allSettled(els.filter((el) => el.paused).map((el) => el.play())), sleep(2000)]);
  const t0 = els.map((el) => el.currentTime);
  const f0 = els.map(frames);
  await sleep(5000);
  const media = els.map((el, i) => ({
    played: el.currentTime - t0[i],
    frames: frames(el) - f0[i],
    width: el.videoWidth || 0,
    ready: el.readyState,
    error: el.error ? `${el.error.code} ${el.error.message}`.trim() : null,
  }));
  const best = media.reduce((a, m) => (m.frames > (a ? a.frames : -1) ? m : a), null);
  const text = (document.body && document.body.innerText) || '';
  const message = text.match(/.{0,50}(not supported in this browser|cannot play the video|unsupported browser|update your browser).{0,40}/i);
  return {
    ok: !message && media.some((m) => !m.error && (m.width > 0 ? m.ready >= 2 : m.played >= 1)),
    elements: els.length,
    played: best ? best.played.toFixed(1) : '0.0',
    frames: best ? best.frames : 0,
    width: best ? best.width : 0,
    error: (message && message[0].trim()) || media.map((m) => m.error).find(Boolean) || (els.length ? null : 'no media element'),
  };
})()
