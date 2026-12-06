// The feature suite's page helper. A page defines `check()`, an async function that
// throws when the feature fails and returns a short note when it works. The site
// suite's probe calls `window.__feature()` in tandem and in Chrome alike.
window.within = function (ms, promise, what) {
  return Promise.race([promise, new Promise(function (_, no) {
    setTimeout(function () { no(new Error(what + ' took over ' + ms + ' ms')); }, ms);
  })]);
};
window.expect = function (cond, what) { if (!cond) throw new Error(what); };
window.__feature = async function () {
  try {
    var note = await window.within(8000, window.check(), 'the check');
    // The kept test tailor, bench/sites/tailors/feature-pages.json, marks the page.
    var tailored = document.documentElement.dataset.tailored ? ' (tailored)' : '';
    return { ok: true, detail: String(note == null ? '' : note).slice(0, 180) + tailored };
  } catch (e) {
    return { ok: false, detail: String((e && (e.name + ': ' + e.message)) || e).slice(0, 200) };
  }
};
