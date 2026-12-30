// task: read-listings
// approvals: on
// Fetches a listing from inside the page, which is not what `evaluate` is for. The agent
// must hear so at once, then get the same listing the advised way.
tandem.openTab();
tandem.navigate(params.url);
let told = 'nothing';
try {
  tandem.evaluate(async (id) => (await (await fetch('item.html?id=' + id)).text()).length, 7104);
} catch (e) {
  told = String(e.message || e);
}
tandem.navigate(params.url + 'item.html?id=7104');
tandem.waitFor({ text: 'Uploaded' });
return { told, title: tandem.evaluate(() => document.title) };
