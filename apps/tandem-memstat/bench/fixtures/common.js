// Shared by the fixture pages. Everything comes from a fixed seed, so each run
// builds the same content.
'use strict';

// The tab's own seed, from `?seed=`. Two tabs of one kind then hold different
// content, as two real articles do. Without it a page is as it always was.
const TAB_SEED = Number(new URLSearchParams(location.search).get('seed')) || 0;

// A small seeded random number generator (mulberry32).
function seeded(seed) {
  let a = (seed + TAB_SEED * 7919) >>> 0;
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
// With `?served=1` the server makes the picture and the page loads it over HTTP, as
// real pages do. Otherwise it is a blob, whose bytes the browser process holds.
function pictureImage(rand, w, h) {
  const img = new Image(w, h);
  if (OPTIONS.get('served') === '1') {
    img.src = `/__picture?seed=${Math.floor(rand() * 1e9)}&w=${w}&h=${h}`;
    return img;
  }
  picture(rand, w, h).toBlob((blob) => {
    img.src = URL.createObjectURL(blob);
  }, 'image/png');
  return img;
}

// The same page on another fixture site, such as `ads`.
function crossSite(name, path) {
  return `${location.protocol}//${name}.localhost:${location.port}/${path}`;
}

// Runs `step` every `every` ms while the tab is on screen, as a person using it
// would, and stops when it is hidden. Every browser shows the tab for the same
// time, so each does the same work.
function whileVisible(step, every = 250) {
  let timer = null;
  const update = () => {
    const visible = document.visibilityState === 'visible';
    if (visible && !timer) timer = setInterval(step, every);
    if (!visible && timer) {
      clearInterval(timer);
      timer = null;
    }
  };
  document.addEventListener('visibilitychange', update);
  update();
}

// Options for the energy benchmark, off unless the URL asks:
// `still=1` leaves the page alone on screen, as a page left open is.
// `scroll=smooth` scrolls it without pause, 600 px a second, back to the top at
// the end, and reports its frame rate every 10 s at `/__frames`.
const OPTIONS = new URLSearchParams(location.search);

// Tells the benchmark whether the page is on screen, each time that changes,
// so it can check that every browser shows its front tab alike.
function reportVisibility() {
  fetch(`/__visible?state=${document.visibilityState}`).catch(() => {});
}
document.addEventListener('visibilitychange', reportVisibility);

// Scrolls by time, not by frame, so a 120 Hz display scrolls as far as a
// 60 Hz one.
function scrollSmoothly() {
  const el = () => scrollTarget || document.scrollingElement;
  let last = performance.now();
  let frames = 0;
  let since = last;
  const frame = (now) => {
    const e = el();
    if (e.scrollTop + e.clientHeight >= e.scrollHeight - 1) e.scrollTop = 0;
    else e.scrollTop += ((now - last) * 600) / 1000;
    last = now;
    frames++;
    if (now - since >= 10000) {
      fetch(`/__frames?fps=${Math.round((frames * 1000) / (now - since))}`).catch(() => {});
      frames = 0;
      since = now;
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}

// Adds the scroll probe, which takes over once loaded.
function loadScrollProbe() {
  const script = document.createElement('script');
  script.src = '/scrollprobe.js';
  document.head.appendChild(script);
}

// By default a page reads down: it scrolls a little at a time while on screen.
// A page that scrolls inside an element sets `scrollTarget` to it.
let scrollTarget = null;
let ownUse = false;
addEventListener('load', () => {
  // Tells the benchmark how much of the window the browser leaves to pages.
  fetch(`/__viewport?w=${innerWidth}&h=${innerHeight}`).catch(() => {});
  reportVisibility();
  // `probe=scroll` times the page's frames for `just scroll-bench` and leaves it
  // otherwise still. See scrollprobe.js.
  if (OPTIONS.get('probe') === 'scroll') return loadScrollProbe();
  if (OPTIONS.get('scroll') === 'smooth') return scrollSmoothly();
  if (ownUse || OPTIONS.get('still') === '1') return;
  whileVisible(() => (scrollTarget || document.scrollingElement).scrollBy(0, 160));
});
