// Shared by the fixture pages. Everything comes from a fixed seed, so each run
// builds the same content.
'use strict';

// A small seeded random number generator (mulberry32).
function seeded(seed) {
  let a = seed >>> 0;
  return function () {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const WORDS = (
  'the of and to in is was for on that with as by at from his an were are which this be ' +
  'browser engine page render process memory tab window site script layout paint frame ' +
  'network cache storage history session cookie agent model token user search result ' +
  'history river mountain city winter market harbour council library garden station'
).split(' ');

function words(rand, n) {
  const out = [];
  for (let i = 0; i < n; i++) out.push(WORDS[Math.floor(rand() * WORDS.length)]);
  return out.join(' ');
}

function sentence(rand) {
  const s = words(rand, 8 + Math.floor(rand() * 14));
  return s.charAt(0).toUpperCase() + s.slice(1) + '.';
}

function paragraph(rand, sentences) {
  const out = [];
  for (let i = 0; i < sentences; i++) out.push(sentence(rand));
  return out.join(' ');
}

// Draws a picture of `w` by `h` on a canvas, from `rand`.
function picture(rand, w, h) {
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d');
  const hue = Math.floor(rand() * 360);
  ctx.fillStyle = `hsl(${hue} 40% 70%)`;
  ctx.fillRect(0, 0, w, h);
  for (let i = 0; i < 40; i++) {
    ctx.fillStyle = `hsl(${(hue + rand() * 120) % 360} 50% ${30 + rand() * 50}%)`;
    ctx.beginPath();
    ctx.arc(rand() * w, rand() * h, 10 + rand() * w * 0.2, 0, Math.PI * 2);
    ctx.fill();
  }
  // Noise, so the image does not compress to nothing.
  const img = ctx.getImageData(0, 0, w, h);
  for (let i = 0; i < img.data.length; i += 4) img.data[i] ^= Math.floor(rand() * 32);
  ctx.putImageData(img, 0, 0);
  return canvas;
}

// An <img> holding a PNG of a picture, as a page's images would be.
function pictureImage(rand, w, h) {
  const img = new Image(w, h);
  picture(rand, w, h).toBlob((blob) => {
    img.src = URL.createObjectURL(blob);
  }, 'image/png');
  return img;
}

// The same page on another fixture site, such as `ads`.
function crossSite(name, path) {
  return `${location.protocol}//${name}.localhost:${location.port}/${path}`;
}
