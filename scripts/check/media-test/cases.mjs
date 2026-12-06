// The media test's cases. Each has a suite, what it needs, and how it runs.
//
// Suites:
//   local  plays checked-in files from a local server. No network. Fit for CI.
//   drm    Widevine. Needs the network: the CDM downloads on first launch.
//   sites  real sites, logged out. Needs the network, and sites change.
//
// `needs: ['codecs']` marks a case that only passes in a CEF build with
// proprietary codecs (H.264 and AAC). On a build without them, its failure is
// reported as a known gap, not a failure, unless `--require codecs` is passed.


const H264 = 'video/mp4; codecs="avc1.42E01E"';
const AAC = 'audio/mp4; codecs="mp4a.40.2"';

/** Types whose support the report lists, and that decide if the build has codecs. */
export const CODEC_TYPES = { H264, AAC };

const file = (name, path, kind, needs = []) => ({
  suite: 'local', name, needs, call: ['playFile', `/fixtures/${path}`, kind],
});

// Google's public Widevine test stream, which has VP9, H.264, Opus and AAC tracks.
const shaka = (name, video, audio, needs) => ({
  suite: 'drm', name, needs,
  call: ['shaka', 'https://storage.googleapis.com/shaka-demo-assets/angel-one-widevine/dash.mpd',
    'https://cwip-shaka-proxy.appspot.com/no_auth', video, audio],
});

export const CASES = [
  file('VP9 and Opus in WebM', 'vp9-opus.webm', 'video'),
  file('AV1 in MP4', 'av1.mp4', 'video'),
  file('MP3', 'mp3.mp3', 'audio'),
  file('FLAC', 'flac.flac', 'audio'),
  file('H.264 and AAC in MP4', 'h264-aac.mp4', 'video', ['codecs']),
  file('AAC in M4A', 'aac.m4a', 'audio', ['codecs']),
  file('HE-AAC in M4A', 'he-aac.m4a', 'audio', ['codecs']),
  file('HE-AAC v2 in M4A', 'he-aac-v2.m4a', 'audio', ['codecs']),
  file('H.264 High in MP4', 'h264-high.mp4', 'video', ['codecs']),
  file('H.264 at 32 by 32, under the hardware minimum', 'h264-tiny.mp4', 'video', ['codecs']),
  {
    suite: 'local', name: 'HE-AAC through Media Source', needs: ['codecs'],
    call: ['playMse', '/fixtures/he-aac-frag.mp4', 'audio/mp4; codecs="mp4a.40.5"'],
  },
  {
    suite: 'local', name: 'AAC in ADTS through Media Source', needs: ['codecs'],
    call: ['playMse', '/fixtures/aac.adts', 'audio/aac'],
  },
  {
    suite: 'local', name: 'H.264 and AAC through Media Source', needs: ['codecs'],
    call: ['playMse', '/fixtures/h264-aac-frag.mp4', 'video/mp4; codecs="avc1.42E01E, mp4a.40.2"'],
  },

  {
    suite: 'drm', name: 'Widevine with VP9 and Opus', needs: [],
    call: ['widevine', [{
      initDataTypes: ['cenc'],
      videoCapabilities: [{ contentType: 'video/webm; codecs="vp9"' }],
      audioCapabilities: [{ contentType: 'audio/webm; codecs="opus"' }],
    }], 150000],
  },
  {
    suite: 'drm', name: 'Widevine with H.264 and AAC', needs: ['codecs'],
    call: ['widevine', [{
      initDataTypes: ['cenc'],
      videoCapabilities: [{ contentType: H264 }],
      audioCapabilities: [{ contentType: AAC }],
    }], 30000],
  },
  // The AAC that open.spotify.com asks Widevine for, as seen in a background run in
  // November 2026. It also offers FLAC and Opus, which work without codecs, so they
  // are left out here: this case checks the AAC most tracks use.
  {
    suite: 'drm', name: 'Widevine with Spotify\'s audio', needs: ['codecs'],
    call: ['widevine', [{
      initDataTypes: ['cenc'],
      audioCapabilities: [
        { contentType: AAC, robustness: 'SW_SECURE_CRYPTO' },
        { contentType: 'audio/mp4; codecs="mp4a.40.5"', robustness: 'SW_SECURE_CRYPTO' },
      ],
      distinctiveIdentifier: 'optional', persistentState: 'optional', sessionTypes: ['temporary'],
    }], 30000],
  },
  shaka('Encrypted VP9 and Opus stream (Shaka demo)', 'vp09', 'opus', []),
  shaka('Encrypted H.264 and AAC stream (Shaka demo)', 'avc1', 'mp4a', ['codecs']),

  { suite: 'sites', name: 'YouTube', needs: [], url: 'https://www.youtube.com/watch?v=aqz-KE-bpKQ' },
  { suite: 'sites', name: 'Twitch', needs: ['codecs'], url: 'https://www.twitch.tv/' },
  { suite: 'sites', name: 'Kick', needs: ['codecs'], url: 'https://kick.com/' },
  { suite: 'sites', name: 'Vimeo', needs: ['codecs'], url: 'https://vimeo.com/76979871' },
  { suite: 'sites', name: 'X', needs: ['codecs'], url: 'https://x.com/NASA' },
  { suite: 'sites', name: 'Reddit', needs: ['codecs'], url: 'https://www.reddit.com/r/nextfuckinglevel/top/?t=week' },
  { suite: 'sites', name: 'TikTok', needs: ['codecs'], url: 'https://www.tiktok.com/@scout2015/video/6718335390845095173' },
];
