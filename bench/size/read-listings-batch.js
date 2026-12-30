// task: read-listings
// approvals: on
// Opens every listing in one tab and reads each with a page script, in one run.
tandem.openTab();
const out = [];
for (let id = 7101; id <= 7118; id++) {
  tandem.navigate(params.url + 'item.html?id=' + id);
  tandem.waitFor({ text: 'Uploaded' });
  out.push(tandem.evaluate((id) => {
    const t = document.body.innerText;
    const g = (s) => document.querySelector(s)?.innerText;
    return {
      id,
      size: g('[data-testid="item-size"]'),
      price: g('[data-testid="item-price"]'),
      sold: /\bSold\b/.test(t.slice(0, 3000)),
      bundle: (t.match(/.{0,20}(bundle|discount).{0,20}/i) || [''])[0],
    };
  }, id));
}
return out;
