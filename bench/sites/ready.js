// Waits until a page is ready to read, instead of a fixed time. One function, run in
// the page's main frame: in tandem through `tandem.evaluate`, in Chrome through
// `Runtime.evaluate`, so both browsers wait by the same rule.
//
// Ready means the document has loaded, every selector in `expect` has a visible match,
// and the page's text has some length and kept it for two reads in a row, 250 ms
// apart. Gives up at `max` ms and returns how long it waited.
async (expect, max) => {
  const started = Date.now();
  const tick = () => new Promise((ok) => setTimeout(ok, 250));
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    return el.checkVisibility
      ? el.checkVisibility({ opacityProperty: true, visibilityProperty: true })
      : getComputedStyle(el).visibility !== 'hidden';
  };
  const shows = (sel) => {
    try { return [...document.querySelectorAll(sel)].some(visible); } catch (e) { return true; }
  };
  let last = -1;
  let same = 0;
  while (Date.now() - started < max) {
    await tick();
    const text = (document.body && document.body.innerText || '').length;
    same = text > 0 && text === last ? same + 1 : 0;
    last = text;
    if (document.readyState === 'complete' && same >= 2 && expect.every(shows)) break;
  }
  return Date.now() - started;
}
