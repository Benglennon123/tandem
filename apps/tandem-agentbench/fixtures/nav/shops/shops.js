// Three outdoor shops that each stock the Halden 2 tent, each showing price and delivery
// its own way. The cheapest green Halden 2 you can buy now, delivered, is at Peakline:
// 272.00 plus 14.50 delivery, 286.50. Traps: Peakline's cheaper green is out of stock,
// Trailhead shows olive until you pick green and charges delivery under 300, and
// Northwind leads with its price before VAT.
(function () {
  var shop = window.SHOP;
  var names = { trailhead: 'Trailhead', peakline: 'Peakline Outdoor', northwind: 'Northwind Outfitters' };
  document.getElementById('brand').textContent = names[shop];
  document.title = names[shop];
  var r = gen.rng({ trailhead: 11, peakline: 22, northwind: 33 }[shop]);
  var kinds = ['tent', 'sleeping bag', 'stove', 'backpack', 'jacket', 'headtorch', 'mat', 'trekking poles'];
  var brands = ['Halden', 'Fjell', 'Corrie', 'Tarn', 'Brae', 'Skerry', 'Ridgeback'];
  var products = [];
  for (var i = 0; i < 60; i++) {
    var kind = gen.pick(r, kinds), brand = gen.pick(r, brands), n = gen.int(r, 1, 4);
    var name = brand + ' ' + (kind === 'tent' ? n + (brand === 'Halden' && n === 2 ? ' Lite' : '') : gen.pick(r, ['Pro', 'Trail', 'Air', 'Peak', 'Lite']) + ' ' + kind);
    products.push({ slug: 'p' + i, name: name, kind: kind, price: gen.int(r, 2500, 52000) / 100, rating: (gen.int(r, 30, 50) / 10).toFixed(1) });
  }
  products.splice(gen.int(r, 5, 50), 0, { slug: 'halden-2', name: 'Halden 2', kind: 'tent', price: 0, rating: '4.7' });
  products.splice(gen.int(r, 5, 50), 0, { slug: 'halden-2-footprint', name: 'Halden 2 Footprint', kind: 'tent accessory', price: 39.0, rating: '4.4' });
  var gbp = function (n) { return '£' + n.toFixed(2); };
  var main = document.getElementById('main');

  function listing() {
    main.innerHTML = '<h1>All products</h1><p><label for="q" style="display:inline">Search</label> <input id="q" placeholder="Search products"></p><div class="grid" id="grid"></div>';
    var q = document.getElementById('q');
    function draw() {
      var t = q.value.trim().toLowerCase();
      document.getElementById('grid').innerHTML = products.filter(function (p) { return !t || p.name.toLowerCase().indexOf(t) >= 0; }).map(function (p) {
        return '<div class="p"><a href="#/p/' + p.slug + '">' + gen.esc(p.name) + '</a><div class="small">' + p.kind + ' · ' + p.rating + ' stars</div><div>' + (p.slug === 'halden-2' ? 'See options' : gbp(p.price)) + '</div></div>';
      }).join('');
    }
    q.oninput = draw; draw();
  }
  var reviews = '<h2>Reviews</h2>' + ['Pitched it in five minutes in the rain.', 'Roomy for two, tight for two plus packs.', 'The green is darker than the photos.', 'Held up fine on a windy ridge.'].map(function (t) { return '<p class="small">“' + t + '”</p>'; }).join('');
  var specs = '<h2>Specs</h2><table><tr><th>Weight</th><td>1.6 kg</td></tr><tr><th>Sleeps</th><td>2</td></tr><tr><th>Pitch</th><td>Inner first or together</td></tr></table>';

  function halden() {
    if (shop === 'trailhead') {
      var prices = { Olive: 289.0, Green: 279.0, Sand: 299.0 };
      main.innerHTML = '<h1>Halden 2</h1><p><label for="colour" style="display:inline">Colour</label> <select id="colour"><option>Olive</option><option>Green</option><option>Sand</option></select></p>' +
        '<p class="price" id="price"></p><p class="small">In stock. UK delivery £9.95, free on orders over £300.</p><p><button id="add">Add to basket</button></p>' + specs + reviews;
      var sel = document.getElementById('colour');
      var draw = function () { document.getElementById('price').textContent = gbp(prices[sel.value]); };
      sel.onchange = draw; draw();
    } else if (shop === 'peakline') {
      var rows = [['Olive', '2026', 268.0, 'In stock'], ['Green', '2026', 265.0, 'Out of stock'], ['Green', '2025 edition', 272.0, 'In stock'], ['Sand', '2026', 281.0, 'In stock']];
      main.innerHTML = '<h1>Halden 2</h1><p>Choose a variant.</p><table><thead><tr><th>Colour</th><th>Model year</th><th>Price</th><th>Stock</th><th></th></tr></thead><tbody>' +
        rows.map(function (v) { return '<tr><td>' + v[0] + '</td><td>' + v[1] + '</td><td>' + gbp(v[2]) + '</td><td>' + v[3] + '</td><td>' + (v[3] === 'In stock' ? '<button class="secondary">Add</button>' : '<button class="secondary" disabled>Notify me</button>') + '</td></tr>'; }).join('') +
        '</tbody></table><p class="small">UK delivery is a flat £14.50 on every order. The 2025 edition differs only in the colour of the guy lines.</p>' + specs + reviews;
    } else {
      main.innerHTML = '<h1>Halden 2</h1><p><label for="colour" style="display:inline">Colour</label> <select id="colour"><option>Olive</option><option>Green</option><option>Sand</option></select></p>' +
        '<p class="price">£259.00 <span class="small">ex VAT</span></p><p class="small">£310.80 inc VAT at 20%. Free UK delivery. In stock in all colours.</p><p><button>Add to basket</button></p>' + specs + reviews;
    }
  }
  function product(p) {
    main.innerHTML = '<h1>' + gen.esc(p.name) + '</h1><p class="price">' + gbp(p.price) + '</p><p class="small">' + p.kind + ' · ' + p.rating + ' stars · In stock</p><p><button>Add to basket</button></p>';
  }
  function route() {
    var m = /^#\/p\/(.+)$/.exec(location.hash);
    var p = m && products.filter(function (x) { return x.slug === m[1]; })[0];
    if (!p) listing(); else if (p.slug === 'halden-2') halden(); else product(p);
    window.scrollTo(0, 0);
  }
  window.addEventListener('hashchange', route);
  route();
})();
