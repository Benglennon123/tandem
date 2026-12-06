() => {
  // Reads a fingerprint page after it has run, the same code in every browser and
  // tool. Returns a JSON string, so each tool hands it back the same way.
  // Written as one arrow function: Playwright MCP, Chrome DevTools MCP and tandem's
  // evaluate all take a function's source.
  const out = { url: location.href, title: document.title };
  if (window.__fp) out.probe = window.__fp;
  // bot.sannysoft.com: each test is a row whose result cell is classed passed, warn
  // or failed.
  const rows = [];
  for (const tr of document.querySelectorAll('tr')) {
    const cells = tr.querySelectorAll('td');
    if (cells.length < 2) continue;
    const result = cells[cells.length - 1];
    const cls = ['failed', 'warn', 'passed'].find((c) => result.classList.contains(c));
    if (!cls) continue;
    rows.push({ test: cells[0].innerText.trim().replace(/\s+/g, ' '), result: cls, value: result.innerText.trim().replace(/\s+/g, ' ').slice(0, 160) });
  }
  if (rows.length) out.rows = rows;
  // CreepJS: its headless section keeps each check's result in markup, not text.
  // Each score opens a list such as "noPlugins: false", read here as the checks that
  // came out true.
  const headless = document.getElementById('headless-resistance-detection-results');
  if (headless) {
    out.creep = {};
    for (const [cls, key] of [['like-headless-rating', 'like headless'], ['headless-rating', 'headless'], ['stealth-rating', 'stealth']]) {
      const el = headless.querySelector(`.${cls}`);
      if (!el) continue;
      const score = /(\d+)%/.exec(el.textContent);
      const list = el.querySelector('.modal-content div');
      const hits = list ? [...list.innerHTML.matchAll(/(\w+): true/g)].map((m) => m[1]) : [];
      out.creep[key] = { score: score ? Number(score[1]) : null, hits };
    }
  }
  // Whether the page has finished, so a run can read it as soon as it has instead of
  // after a fixed wait. The probe sets done. sannysoft fills its last results after
  // a permission query, a broken image's error and its fingerprint scan. CreepJS
  // draws its scores when every check is in.
  if (out.probe) out.ready = out.probe.done === true;
  else if (document.getElementById('broken-image-dimensions')) {
    const classed = (id) => ['failed', 'passed'].some((c) => document.getElementById(id)?.classList.contains(c));
    out.ready = classed('broken-image-dimensions') && classed('webgl-vendor')
      && !!document.getElementById('permissions-result')?.textContent.trim()
      && !!document.querySelector('#fp2 tr') && !!document.getElementById('fp')?.textContent.trim();
  } else if (headless) out.ready = ['headless', 'like headless', 'stealth'].every((k) => typeof out.creep[k]?.score === 'number');
  else out.ready = false;
  if (!out.probe && !out.creep && !out.rows) out.text = (document.body ? document.body.innerText : '').slice(0, 40000);
  return JSON.stringify(out);
}
