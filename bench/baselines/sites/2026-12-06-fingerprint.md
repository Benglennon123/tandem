# Fingerprint comparison, 2026-12-06T00:08:51.465Z

Kept by `just fingerprint`, run 2 of 2. Run 1 (`2026-12-06-fingerprint-run1.json`) read the same, except that the tandem human tab's outer size was its window's. See docs/site-compat.md.

| Setup | Version |
|---|---|
| chrome | Chrome/158.0.8127.108 |
| tandem-human | dev build of 25d28fc8, Chromium 156.0.8078.100 |
| tandem-agent | dev build of 25d28fc8, Chromium 156.0.8078.100 |
| playwright | @playwright/mcp@0.0.86, headless, HeadlessChrome 158 |
| chrome-devtools | chrome-devtools-mcp@1.14.0, headless, HeadlessChrome 158 |
| browser-use | browser-use[cli]==1.0.9, headless, HeadlessChrome 158 |

## CreepJS scores

| Setup | headless | like headless | stealth |
|---|---:|---:|---:|
| chrome | 0% | 25% (hasKnownBgColor, noContentIndex, noContactsManager, noDownlinkMax) | 0% |
| tandem-human | 0% | 25% (hasKnownBgColor, noContentIndex, noContactsManager, noDownlinkMax) | 0% |
| tandem-agent | 0% | 25% (hasKnownBgColor, noContentIndex, noContactsManager, noDownlinkMax) | 0% |
| playwright | 67% (hasHeadlessUA, hasHeadlessWorkerUA) | 44% (hasKnownBgColor, prefersLightColor, noTaskbar, hasVvpScreenRes, noContentIndex, noContactsManager, noDownlinkMax) | 0% |
| chrome-devtools | 100% (webDriverIsOn, hasHeadlessUA, hasHeadlessWorkerUA) | 31% (hasKnownBgColor, noTaskbar, noContentIndex, noContactsManager, noDownlinkMax) | 0% |
| browser-use | 100% (webDriverIsOn, hasHeadlessUA, hasHeadlessWorkerUA) | 31% (hasKnownBgColor, noTaskbar, noContentIndex, noContactsManager, noDownlinkMax) | 0% |

## bot.sannysoft.com, tests not passed

- **chrome**: none
- **tandem-human**: none
- **tandem-agent**: none
- **playwright**: User Agent (Old) (failed: Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/158.0.0.0 Safari/537.36)
- **chrome-devtools**: User Agent (Old) (failed: Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/158.0.0.0 Safari/537.36); WebDriver (New) (failed: present (failed))
- **browser-use**: User Agent (Old) (failed: Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/158.0.0.0 Safari/537.36); WebDriver (New) (failed: present (failed))

## Probe page flags

- **chrome**: none
- **tandem-human**: outer window size 0; document.hasFocus() false
- **tandem-agent**: outer window size 0
- **playwright**: HeadlessChrome in the user agent; HeadlessChrome in a worker's user agent; outer window size 0; screen with no taskbar or menu bar (avail size equals size)
- **chrome-devtools**: navigator.webdriver true; HeadlessChrome in the user agent; HeadlessChrome in a worker's user agent; outer window size 0; screen with no taskbar or menu bar (avail size equals size)
- **browser-use**: navigator.webdriver true; HeadlessChrome in the user agent; HeadlessChrome in a worker's user agent; outer window size 0; document.hasFocus() false; screen with no taskbar or menu bar (avail size equals size)

## Probe page values

| Signal | chrome | tandem-human | tandem-agent | playwright | chrome-devtools | browser-use |
|---|---|---|---|---|---|---|
| userAgent | "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36" | "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36" | "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36" | "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/158.0.0.0 Safari/ | "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/158.0.0.0 Safari/ | "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/158.0.0.0 Safari/ |
| brands | ["Chromium 158","Not.A/Brand 24","Google Chrome 158"] | ["Not:A-Brand 8","Chromium 156"] | ["Not:A-Brand 8","Chromium 156"] | ["Chromium 158","Not.A/Brand 24","Google Chrome 158"] | ["Chromium 158","Not.A/Brand 24","Google Chrome 158"] | ["Chromium 158","Not.A/Brand 24","Google Chrome 158"] |
| fullVersionList | ["Chromium 158.0.8127.108","Not.A/Brand 24.0.0.0","Google Chrome 158.0.8127.108"] | ["Not:A-Brand 8.0.0.0","Chromium 156.0.8078.100"] | ["Not:A-Brand 8.0.0.0","Chromium 156.0.8078.100"] | ["Chromium 158.0.8127.108","Not.A/Brand 24.0.0.0","Google Chrome 158.0.8127.108"] | ["Chromium 158.0.8127.108","Not.A/Brand 24.0.0.0","Google Chrome 158.0.8127.108"] | ["Chromium 158.0.8127.108","Not.A/Brand 24.0.0.0","Google Chrome 158.0.8127.108"] |
| webdriver | false | false | false | false | true | true |
| runtimeLeak | false | false | false | false | false | false |
| plugins | ["PDF Viewer","Chrome PDF Viewer","Chromium PDF Viewer","Microsoft Edge PDF Viewer","WebKit built-in PDF"] | ["PDF Viewer","Chrome PDF Viewer","Chromium PDF Viewer","Microsoft Edge PDF Viewer","WebKit built-in PDF"] | ["PDF Viewer","Chrome PDF Viewer","Chromium PDF Viewer","Microsoft Edge PDF Viewer","WebKit built-in PDF"] | ["PDF Viewer","Chrome PDF Viewer","Chromium PDF Viewer","Microsoft Edge PDF Viewer","WebKit built-in PDF"] | ["PDF Viewer","Chrome PDF Viewer","Chromium PDF Viewer","Microsoft Edge PDF Viewer","WebKit built-in PDF"] | ["PDF Viewer","Chrome PDF Viewer","Chromium PDF Viewer","Microsoft Edge PDF Viewer","WebKit built-in PDF"] |
| languages | ["en-GB","en-US","en"] | ["en-GB","en-US","en"] | ["en-GB","en-US","en"] | ["en-GB","en-US","en"] | ["en-GB","en-US","en"] | ["en-GB","en-US","en"] |
| intlLocale | "en-GB" | "en-GB" | "en-GB" | "en-GB" | "en-GB" | "en-GB" |
| outer | [1280,820] | [0,0] | [0,0] | [0,0] | [0,0] | [0,0] |
| inner | [1280,733] | [1512,949] | [1512,949] | [1280,720] | [1200,2029] | [1440,813] |
| screen | [1512,982,1512,949,30] | [1512,982,1512,949,30] | [1512,982,1512,949,30] | [1280,720,1280,720,24] | [3840,2160,3840,2160,24] | [800,600,800,600,24] |
| hasFocus | true | false | true | true | true | false |
| visibility | "visible" | "visible" | "visible" | "visible" | "visible" | "visible" |
| notification | "default" | "default" | "default" | "default" | "default" | "default" |
| notificationQuery | "prompt" | "prompt" | "prompt" | "prompt" | "prompt" | "prompt" |
| webglRenderer | "ANGLE (Apple, ANGLE Metal Renderer: Apple M4 Pro, Unspecified Version)" | "ANGLE (Apple, ANGLE Metal Renderer: Apple M4 Pro, Unspecified Version)" | "ANGLE (Apple, ANGLE Metal Renderer: Apple M4 Pro, Unspecified Version)" | "ANGLE (Apple, ANGLE Metal Renderer: Apple M4 Pro, Unspecified Version)" | "ANGLE (Apple, ANGLE Metal Renderer: Apple M4 Pro, Unspecified Version)" | "ANGLE (Apple, ANGLE Metal Renderer: Apple M4 Pro, Unspecified Version)" |
| chromeKeys | ["app","csi","loadTimes"] | ["app","csi","loadTimes"] | ["app","csi","loadTimes"] | ["app","csi","loadTimes"] | ["app","csi","loadTimes"] | ["app","csi","loadTimes"] |
| codecs | {"h264":"probably","aac":"probably","vp9":"probably"} | {"h264":"probably","aac":"probably","vp9":"probably"} | {"h264":"probably","aac":"probably","vp9":"probably"} | {"h264":"probably","aac":"probably","vp9":"probably"} | {"h264":"probably","aac":"probably","vp9":"probably"} | {"h264":"probably","aac":"probably","vp9":"probably"} |
| pdfViewerEnabled | true | true | true | true | true | true |
| deviceMemory | 16 | 16 | 16 | 16 | 16 | 16 |
| hardwareConcurrency | 12 | 12 | 12 | 12 | 12 | 12 |
