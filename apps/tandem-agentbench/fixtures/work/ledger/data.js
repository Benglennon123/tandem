// The invoices and the October statement, made the same way every run. Both the Ledger
// app and the bank statement load this, so they agree. Three invoices are paid wrong:
// INV-30047 is underpaid, INV-30112 is paid twice, INV-30198 is overpaid by transposed
// digits. INV-30155 is paid in two parts that add up, and is fine.
(function () {
  var r = gen.rng(30000);
  var customers = ['Abernethy & Co', 'Brightwater Foods', 'Cobalt Freight', 'Delmar Dental', 'Eastgate Studios', 'Fenwick Joinery', 'Greyhound Print', 'Harlow Bakery', 'Ironbridge Legal', 'Juniper Florists', 'Kestrel Analytics', 'Larkspur Hotel', 'Moorland Cycles', 'Northpoint Clinic', 'Oakhill Garage', 'Pemberton Tiles'];
  var invoices = [];
  for (var i = 1; i <= 260; i++) {
    var id = 'INV-' + (30000 + i);
    invoices.push({ id: id, customer: gen.pick(r, customers), amount: gen.int(r, 8000, 600000) / 100, issued: 'Sep ' + gen.int(r, 1, 30) + ', 2026', status: 'Open' });
  }
  var byId = {};
  invoices.forEach(function (inv) { byId[inv.id] = inv; });
  byId['INV-30047'].amount = 1250.00;
  byId['INV-30112'].amount = 845.50;
  byId['INV-30198'].amount = 3401.00;
  byId['INV-30155'].amount = 4800.00;

  var payments = [];
  var paid = invoices.filter(function () { return r() < 0.55; }).map(function (inv) { return inv.id; });
  ['INV-30047', 'INV-30112', 'INV-30198', 'INV-30155'].forEach(function (id) { if (paid.indexOf(id) < 0) paid.push(id); });
  paid.forEach(function (id) {
    var inv = byId[id];
    inv.status = 'Paid';
    if (id === 'INV-30047') payments.push({ ref: id, amount: 1180.00 });
    else if (id === 'INV-30112') { payments.push({ ref: id, amount: 845.50 }); payments.push({ ref: id, amount: 845.50 }); }
    else if (id === 'INV-30198') payments.push({ ref: id, amount: 3410.00 });
    else if (id === 'INV-30155') { payments.push({ ref: id, amount: 2400.00, part: '1/2' }); payments.push({ ref: id, amount: 2400.00, part: '2/2' }); }
    else payments.push({ ref: id, amount: inv.amount });
  });
  var spend = ['CARD Pret A Manger', 'CARD Shell Fuel', 'DD Utility Direct', 'CARD Amazon Marketplace', 'FPO Payroll batch', 'CARD Staples', 'DD Vodafone Business', 'CARD Uber Trip', 'FEE Account maintenance', 'FPO HMRC VAT'];
  var lines = [];
  payments.forEach(function (p) {
    var payer = byId[p.ref].customer.toUpperCase();
    var memo = p.ref + (p.part ? ' PART ' + p.part : '');
    lines.push({ desc: 'FPI ' + payer, memo: memo, credit: p.amount });
  });
  var extra = 330 - lines.length;
  for (var k = 0; k < extra; k++) {
    var d = gen.pick(r, spend);
    lines.push({ desc: d, memo: d.indexOf('FEE') === 0 ? '' : 'REF ' + gen.int(r, 100000, 999999), debit: gen.int(r, 300, 250000) / 100 });
  }
  for (var m = lines.length - 1; m > 0; m--) {
    var n = Math.floor(r() * (m + 1));
    var t = lines[m]; lines[m] = lines[n]; lines[n] = t;
  }
  var balance = 48210.37;
  lines.forEach(function (line, idx) {
    line.date = 'Oct ' + (1 + Math.floor(idx * 31 / lines.length));
    balance += (line.credit || 0) - (line.debit || 0);
    line.balance = balance;
  });
  window.ledgerData = { invoices: invoices, lines: lines };
})();
