// task: read-listings
// approvals: on
// Reads one listing's text and cuts it up outside the page, then again inside it.
tandem.openTab();
tandem.navigate(params.url + 'item.html?id=7104');
tandem.waitFor({ text: 'Uploaded' });
const text = tandem.evaluate(() => document.body.innerText);
const inside = tandem.evaluate(() => {
  const t = document.body.innerText;
  const i = t.indexOf(document.querySelector('h1')?.innerText || 'none');
  return {
    buy: /Buy now/.test(t),
    text: t.slice(Math.max(0, i), Math.max(0, i) + 60),
    tests: [...new Set([...document.querySelectorAll('[data-testid]')].map((x) => x.dataset.testid).filter((s) => /item/.test(s)))],
  };
});
return { size: text.split('\n').filter((l) => /size/i.test(l)), inside };
