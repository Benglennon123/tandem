// task: read-listings
// approvals: on
// Reads the results page with a page script, as an agent does before it opens any.
tandem.openTab();
tandem.navigate(params.url);
tandem.waitFor({ text: '£' });
return tandem.evaluate(() => ({
  title: document.title,
  n: document.querySelectorAll('a[href*="item.html"]').length,
  ids: [...document.querySelectorAll('[data-testid^="result-"]')].map((e) => e.dataset.testid).slice(0, 3),
  items: [...document.querySelectorAll('a[href*="item.html"]')].slice(0, 5).map((a) => ({ id: a.href.split('id=')[1], t: a.title || a.innerText.slice(0, 200) })),
}));
