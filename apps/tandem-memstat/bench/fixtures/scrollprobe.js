// The scroll probe for `just scroll-bench`, on with `?probe=scroll`. Once the page
// is on screen and settled, it times its frames three ways, the same code in every
// browser, and reports each at `/__scroll`:
//
// - idle: 1 s with nothing moving, for the rate the browser draws at.
// - script: 3 s of the page scrolling itself by time, 1200 px a second, one step
//   a frame. A frame the main thread misses is a frame the scroll stands still.
// - smooth: the browser's own smooth scroll, down 3000 px and back up, as
//   `scrollTo` with `behavior: 'smooth'`. Chromium and Firefox both run it off
//   the main thread, as they run a trackpad scroll.
//
// Each frame is sent as its time since the frame before, in hundredths of a
// millisecond, negative when the page had not moved since that frame. Frames
// before the first move and after the last are left out.
'use strict';

(() => {
  const SETTLE_MS = 2000;
  const IDLE_MS = 1000;
  const SCRIPT_MS = 3000;
  const SPEED = 1200;
  const SMOOTH_PX = 3000;
  const QUIET_MS = 300;
  const SMOOTH_MAX_MS = 5000;

  const el = () => scrollTarget || document.scrollingElement;
  const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));
  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const shown = () =>
    new Promise((resolve) => {
      const check = () => {
        if (document.visibilityState !== 'visible') return;
        document.removeEventListener('visibilitychange', check);
        resolve();
      };
      document.addEventListener('visibilitychange', check);
      check();
    });

  // Records frames until `done(elapsed, quiet)` says to stop, calling `step`
  // first in each. Returns the frames, trimmed to the moving part when `trim`.
  async function record(step, done, trim) {
    const frames = [];
    let last = await frame();
    const start = last;
    let y = el().scrollTop;
    let quietSince = last;
    for (;;) {
      const now = await frame();
      if (step) step(now - start, now - last);
      const next = el().scrollTop;
      const moved = next !== y;
      const ms = Math.max(1, Math.round((now - last) * 100));
      frames.push(moved ? ms : -ms);
      if (moved) quietSince = now;
      y = next;
      last = now;
      if (done(now - start, now - quietSince)) break;
    }
    if (!trim) return frames;
    const first = frames.findIndex((f) => f > 0);
    if (first < 0) return [];
    let end = frames.length;
    while (frames[end - 1] < 0) end--;
    return frames.slice(first, end);
  }

  function report(phase, frames) {
    const query = `phase=${phase}&dpr=${devicePixelRatio}&f=${frames.join(',')}`;
    return fetch(`/__scroll?${query}`).catch(() => {});
  }

  async function smooth(top) {
    el().scrollTo({ top, behavior: 'smooth' });
    return record(null, (elapsed, quiet) => elapsed > SMOOTH_MAX_MS || (quiet > QUIET_MS && elapsed > QUIET_MS), true);
  }

  async function probe() {
    await shown();
    await wait(SETTLE_MS);
    el().scrollTop = 0;
    await report('idle', await record(null, (elapsed) => elapsed >= IDLE_MS, false));

    const room = () => el().scrollHeight - el().clientHeight;
    const script = await record(
      (elapsed, since) => {
        const e = el();
        if (e.scrollTop >= room() - 1) e.scrollTop = 0;
        else e.scrollTop += (since * SPEED) / 1000;
      },
      (elapsed) => elapsed >= SCRIPT_MS,
      true,
    );
    await report('script', script);

    el().scrollTop = 0;
    await wait(QUIET_MS);
    const down = await smooth(Math.min(SMOOTH_PX, room()));
    const up = await smooth(0);
    await report('smooth', down.concat(up));
    await report('done', []);
  }

  // common.js loads this after the page's load event, so it starts at once.
  probe();
})();
