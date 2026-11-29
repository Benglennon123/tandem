// In-page helpers for the media test. run.mjs loads harness.html from a local
// server, then calls these through the DevTools protocol. Each returns plain data.
'use strict';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const withTimeout = (p, ms) => Promise.race([p, sleep(ms).then(() => 'timeout')]);

// Frames decoded so far, or 0 for audio.
const frames = (el) => (el.getVideoPlaybackQuality ? el.getVideoPlaybackQuality().totalVideoFrames : 0);

// Plays `el` muted and waits until it has played `seconds`, fails, or times out.
async function watch(el, seconds, limitMs) {
  el.muted = true;
  document.body.append(el);
  const played = await withTimeout(el.play().then(() => 'ok', (e) => e.name + ': ' + e.message), 5000);
  const end = performance.now() + limitMs;
  while (performance.now() < end && !el.error && el.currentTime < seconds) await sleep(100);
  const result = {
    ok: !el.error && el.currentTime >= seconds,
    played: el.currentTime.toFixed(1),
    frames: frames(el),
    width: el.videoWidth || 0,
    error: el.error ? `${el.error.code} ${el.error.message}`.trim() : played === 'ok' ? null : played,
  };
  el.remove();
  return result;
}

window.mediaTest = {
  // Which of `types` Media Source Extensions and `canPlayType` accept.
  support(types) {
    const out = {};
    for (const t of types) {
      out[t] = { mse: window.MediaSource ? MediaSource.isTypeSupported(t) : false, element: document.createElement('video').canPlayType(t) };
    }
    return out;
  },

  // Plays a file through a plain <video> or <audio> element.
  playFile(url, kind) {
    const el = document.createElement(kind);
    el.src = url;
    return watch(el, 1.5, 8000);
  },

  // Plays a fragmented file through Media Source Extensions, as streaming sites do.
  async playMse(url, mime) {
    if (!window.MediaSource || !MediaSource.isTypeSupported(mime)) return { ok: false, error: `MediaSource rejects ${mime}` };
    const data = await (await fetch(url)).arrayBuffer();
    const ms = new MediaSource();
    const el = document.createElement('video');
    el.src = URL.createObjectURL(ms);
    await new Promise((r) => ms.addEventListener('sourceopen', r, { once: true }));
    const sb = ms.addSourceBuffer(mime);
    const failed = await new Promise((r) => {
      sb.addEventListener('updateend', () => r(null), { once: true });
      sb.addEventListener('error', () => r('appending to the SourceBuffer failed'), { once: true });
      sb.appendBuffer(data);
    });
    if (failed) return { ok: false, error: failed };
    ms.endOfStream();
    return watch(el, 1.5, 8000);
  },

  // Asks for Widevine, retrying while the CDM downloads, for up to `limitMs`.
  async widevine(config, limitMs) {
    const end = performance.now() + limitMs;
    let last = null;
    while (performance.now() < end) {
      try {
        const access = await navigator.requestMediaKeySystemAccess('com.widevine.alpha', config);
        await access.createMediaKeys();
        return { ok: true, waited: Math.round((limitMs - (end - performance.now())) / 1000) + 's' };
      } catch (e) {
        last = `${e.name}: ${e.message}`;
      }
      await sleep(5000);
    }
    return { ok: false, error: last };
  },

  // Plays a Widevine-encrypted DASH stream with Shaka Player. Needs the network.
  // Only tracks whose codecs start with `videoCodec` and `audioCodec` may play.
  async shaka(manifest, licenseServer, videoCodec, audioCodec) {
    if (!window.shaka) {
      await new Promise((r, j) => {
        const s = document.createElement('script');
        s.src = 'https://cdnjs.cloudflare.com/ajax/libs/shaka-player/4.3.6/shaka-player.compiled.js';
        s.onload = r;
        s.onerror = () => j(new Error('could not load Shaka Player'));
        document.head.append(s);
      });
    }
    shaka.polyfill.installAll();
    const el = document.createElement('video');
    el.muted = true;
    document.body.append(el);
    const player = new shaka.Player();
    await player.attach(el);
    // After loading, Shaka keeps only one codec family, falling back to whatever
    // plays. So ask for the wanted codecs first, then check what it picked.
    const wanted = (t) => (t.videoCodec || '').startsWith(videoCodec) && (t.audioCodec || '').startsWith(audioCodec);
    player.configure({
      preferredVideoCodecs: [videoCodec],
      preferredAudioCodecs: [audioCodec],
      drm: { servers: { 'com.widevine.alpha': licenseServer } },
    });
    try {
      await player.load(manifest);
    } catch (e) {
      await player.destroy();
      return { ok: false, error: `Shaka error ${e.code}` };
    }
    const track = player.getVariantTracks().find(wanted);
    if (!track) {
      await player.destroy();
      return { ok: false, error: `no playable ${videoCodec}/${audioCodec} track` };
    }
    player.configure({ abr: { enabled: false } });
    player.selectVariantTrack(track, true);
    const result = await watch(el, 3, 15000);
    const active = player.getVariantTracks().find((t) => t.active);
    await player.destroy();
    const codecs = active ? `${active.videoCodec}/${active.audioCodec}` : null;
    if (active && wanted(active)) return { ...result, codecs };
    return { ...result, ok: false, codecs, error: `played ${codecs} instead` };
  },
};
