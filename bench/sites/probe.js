// The site suite's in-page probe. One function, run in the page's main frame: in
// tandem through `tandem.evaluate`, in Chrome through `Runtime.evaluate`. Both browsers
// are read by the same code, so neither gets a check the other does not.
//
// `expect` is the site's CSS selectors. `opts.media` is "video", "drm" or null.
// It returns plain JSON. The runner's `sites::probe` module reads it.
async (expect, opts) => {
  const clip = (s, n) => (s || '').replace(/\s+/g, ' ').trim().slice(0, n);
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    return el.checkVisibility
      ? el.checkVisibility({ opacityProperty: true, visibilityProperty: true })
      : getComputedStyle(el).visibility !== 'hidden';
  };
  const all = (sel) => {
    try { return [...document.querySelectorAll(sel)]; } catch (e) { return null; }
  };
  const readExpect = () => expect.map((selector) => {
    const els = all(selector);
    if (!els) return { selector, found: 0, visible: false, invalid: true };
    return { selector, found: els.length, visible: els.some(visible) };
  });

  const out = {
    url: location.href,
    title: clip(document.title, 120),
    ready: document.readyState,
    visibility: document.visibilityState,
    ua: navigator.userAgent,
    text_chars: (document.body && document.body.innerText || '').length,
    expect: readExpect(),
  };

  // A browser error page, rather than the site.
  const html = document.documentElement;
  if (location.protocol === 'chrome-error:' || (document.body && document.body.classList.contains('neterror'))
      || document.getElementById('main-frame-error')) {
    out.problem = clip(document.body && document.body.innerText, 160) || 'browser error page';
  }

  // A bot check or block page the site showed instead of itself.
  const head = clip(document.title + ' ' + (document.body && document.body.innerText || '').slice(0, 3000), 3000);
  const wallText = /just a moment|attention required|access denied|verify (that )?you are (a )?human|prove your humanity|unusual traffic|are you a robot|enable javascript and cookies|request blocked|pardon our interruption|press (&|and) hold|checking your browser/i;
  const wallEls = 'form[action*=validateCaptcha], #captcha-form, form[action*=sorry], #challenge-form, #px-captcha, iframe[src*="challenges.cloudflare.com"], iframe[src*="captcha-delivery.com"], #cf-challenge-running';
  const wallEl = (all(wallEls) || []).find(visible);
  const wallMatch = head.match(wallText);
  if (wallEl || (wallMatch && out.text_chars < 4000)) {
    out.wall = wallEl ? wallEl.tagName.toLowerCase() + (wallEl.id ? '#' + wallEl.id : '') : wallMatch[0];
  } else if (out.text_chars === 0 && document.title === location.hostname.replace(/^www\./, '')) {
    // DataDome and similar serve a blank page titled with the host, with the check in a
    // frame or script.
    out.wall = 'a blank page titled ' + document.title;
  }

  // Text saying this browser is not supported, or asking to update or switch it.
  const said = clip(document.title + ' ' + (document.body && document.body.innerText || '').slice(0, 20000), 20000);
  const unsupported = /(browser|version)[^.!?\n]{0,40}\b(is not|isn't|is no longer|not|no longer) (supported|compatible)|unsupported browser|not supported (on|in|by) (this|your) browser|(update|upgrade) your browser|outdated browser|(switch to|use|try) (a |another )?(supported|different|newer|modern|compatible) browser|download (google )?chrome/i;
  const sayMatch = said.match(unsupported);
  if (sayMatch) {
    const at = sayMatch.index;
    out.unsupported = clip(said.slice(Math.max(0, at - 40), at + sayMatch[0].length + 40), 160);
  }

  // Web APIs sites test for before they offer a feature. Only the missing ones are
  // listed, and the report names those Chrome has.
  const has = {
    RTCPeerConnection: 'RTCPeerConnection' in window,
    getUserMedia: !!(navigator.mediaDevices && navigator.mediaDevices.getUserMedia),
    getDisplayMedia: !!(navigator.mediaDevices && navigator.mediaDevices.getDisplayMedia),
    requestMediaKeySystemAccess: 'requestMediaKeySystemAccess' in navigator,
    MediaSource: 'MediaSource' in window,
    serviceWorker: 'serviceWorker' in navigator,
    PushManager: 'PushManager' in window,
    Notification: 'Notification' in window,
    PublicKeyCredential: 'PublicKeyCredential' in window,
    IdentityCredential: 'IdentityCredential' in window,
    PaymentRequest: 'PaymentRequest' in window,
    WebAssembly: 'WebAssembly' in window,
    webgl2: (() => { try { return !!document.createElement('canvas').getContext('webgl2'); } catch (e) { return false; } })(),
    gpu: 'gpu' in navigator,
    showOpenFilePicker: 'showOpenFilePicker' in window,
    VideoEncoder: 'VideoEncoder' in window,
    AudioWorkletNode: 'AudioWorkletNode' in window,
    WebTransport: 'WebTransport' in window,
    BroadcastChannel: 'BroadcastChannel' in window,
    bluetooth: 'bluetooth' in navigator,
    usb: 'usb' in navigator,
    hid: 'hid' in navigator,
    serial: 'serial' in navigator,
    share: 'share' in navigator,
    clipboardWrite: !!(navigator.clipboard && navigator.clipboard.write),
    requestStorageAccess: 'requestStorageAccess' in document,
    wakeLock: 'wakeLock' in navigator,
    userAgentData: 'userAgentData' in navigator,
    documentPictureInPicture: 'documentPictureInPicture' in window,
    pictureInPictureEnabled: !!document.pictureInPictureEnabled,
    remotePlayback: 'remote' in HTMLMediaElement.prototype,
    presentation: 'presentation' in navigator,
    speechRecognition: 'SpeechRecognition' in window || 'webkitSpeechRecognition' in window,
    speechSynthesis: 'speechSynthesis' in window,
    setAppBadge: 'setAppBadge' in navigator,
    getScreenDetails: 'getScreenDetails' in window,
  };
  out.apis_missing = Object.keys(has).filter((k) => !has[k]);
  // The client hint brands, which some sites check before they say a browser is
  // unsupported.
  if (navigator.userAgentData) {
    out.brands = navigator.userAgentData.brands.map((b) => b.brand + ' ' + b.version).join(', ');
  }

  // A cookie or consent dialog. Noted only: the suite never answers one.
  const consent = all('#onetrust-banner-sdk, [id^=sp_message_container], .fc-consent-root, form[action*="consent."], #CybotCookiebotDialog, [aria-label*=cookie i][role=dialog], [class*=cookie-banner], #didomi-host, .qc-cmp2-container, #usercentrics-root') || [];
  out.consent = consent.some(visible);

  // Spinners still showing when the page should be done.
  out.loaders = (all('[aria-busy=true], [role=progressbar], [class*=spinner i], [class*=loading-indicator i]') || [])
    .filter(visible).length;

  // Sign-in fields that render.
  out.inputs = (all('input[type=email], input[type=password], input[type=text], input[type=tel], input:not([type])') || [])
    .filter(visible).length;
  out.frames = (all('iframe') || []).filter(visible).length;
  // Pictures, drawings and players showing, so a page of only images is not blank.
  out.visuals = (all('img, svg, canvas, video, picture, embed, object') || []).filter(visible).length;

  // What tandem's hiding stylesheet hides. It is the adopted sheet whose every rule is
  // `selector{display:none!important}`. Take it off for a moment, measure what it
  // matched, check the expectations again, and put it back.
  const sheets = document.adoptedStyleSheets || [];
  const ours = sheets.find((s) => {
    try {
      const rules = [...s.cssRules];
      return rules.length > 0 && rules.every((r) => r.style && r.style.length === 1
        && r.style.display === 'none' && r.style.getPropertyPriority('display') === 'important');
    } catch (e) { return false; }
  });
  if (ours) {
    const selectors = [...ours.cssRules].map((r) => r.selectorText);
    const matched = new Map();
    for (let i = 0; i < selectors.length; i += 200) {
      const chunk = selectors.slice(i, i + 200);
      let els = all(chunk.join(','));
      if (els === null) els = chunk.flatMap((s) => all(s) || []);
      for (const el of els) {
        if (matched.has(el)) continue;
        matched.set(el, chunk.find((s) => { try { return el.matches(s); } catch (e) { return false; } }) || '?');
      }
    }
    const top = [...matched.keys()].filter((el) => {
      for (let p = el.parentElement; p; p = p.parentElement) if (matched.has(p)) return false;
      return true;
    });
    document.adoptedStyleSheets = sheets.filter((s) => s !== ours);
    const area = innerWidth * innerHeight || 1;
    // Ads often hold articles, forms, videos and even their own h1 ("Ads" on Google), so
    // only page-level landmarks count, and a heading only if it is every h1 the page has.
    const landmark = 'main, [role=main], [role=search], input[type=search], input[type=email], input[type=password]';
    const h1s = all('h1') || [];
    const holdsHeading = (el) => h1s.length > 0 && h1s.every((h) => el.contains(h));
    const items = top.map((el) => {
      const r = el.getBoundingClientRect();
      const shown = visible(el);
      return {
        selector: clip(matched.get(el), 120),
        tag: el.tagName.toLowerCase() + (el.id ? '#' + clip(el.id, 40) : ''),
        area_pct: shown ? Math.round((r.width * r.height * 100) / area) : 0,
        text_chars: shown ? (el.innerText || '').length : 0,
        landmark: shown && (el.matches(landmark) || !!el.querySelector(landmark) || holdsHeading(el)),
        expected: shown && expect.some((sel) => { try { return el.matches(sel) || !!el.querySelector(sel); } catch (e) { return false; } }),
        shown,
      };
    });
    const withoutSheet = readExpect();
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, ours];
    const flagged = items.filter((it) => it.landmark || it.expected || it.text_chars >= 400 || it.area_pct >= 40);
    out.hidden = {
      rules: selectors.length,
      elements: top.length,
      shown_without: items.filter((it) => it.shown).length,
      text_chars: items.reduce((n, it) => n + it.text_chars, 0),
      flagged: flagged.slice(0, 8),
      expect_without: withoutSheet.filter((e, i) => e.visible && !out.expect[i].visible).map((e) => e.selector),
    };
  }

  // A local feature page's own check, `bench/fixtures/features/feature.js`.
  if (typeof window.__feature === 'function') {
    try { out.feature = await window.__feature(); } catch (e) { out.feature = { ok: false, detail: clip(String(e), 200) }; }
  }

  // Media.
  if (opts && opts.media) {
    const media = {};
    try {
      media.h264 = MediaSource.isTypeSupported('video/mp4; codecs="avc1.42E01E"');
    } catch (e) { media.h264 = false; }
    if (opts.media === 'drm') {
      try {
        await navigator.requestMediaKeySystemAccess('com.widevine.alpha', [{
          initDataTypes: ['cenc'],
          videoCapabilities: [{ contentType: 'video/mp4; codecs="avc1.42E01E"', robustness: 'SW_SECURE_CRYPTO' }],
        }]);
        media.widevine = 'available';
      } catch (e) { media.widevine = clip(e && (e.name + ': ' + e.message), 120); }
    }
    const videos = (all('video') || []);
    media.videos = videos.length;
    const v = videos.filter(visible).sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0] || videos[0];
    if (v && opts.media === 'video') {
      // A player that autoplays is left alone: some pause again when play() is called.
      const before = v.currentTime;
      await new Promise((ok) => setTimeout(ok, 1500));
      const start = v.currentTime > before ? before : v.currentTime;
      if (v.paused || v.currentTime <= before) {
        v.muted = true;
        try {
          await Promise.race([v.play(), new Promise((_, no) => setTimeout(() => no(new Error('play() did not settle in 4 s')), 4000))]);
        } catch (e) { media.play_error = clip(e && (e.name + ': ' + e.message), 160); }
      }
      await new Promise((ok) => setTimeout(ok, 2500));
      media.advanced = v.currentTime > start + 0.2;
      media.time_ms = Math.round(v.currentTime * 1000);
      media.paused = v.paused;
      media.ready_state = v.readyState;
      if (v.error) media.error = clip(v.error.code + ' ' + (v.error.message || ''), 160);
    }
    out.media = media;
  }
  return out;
}
