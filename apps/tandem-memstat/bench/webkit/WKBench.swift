// A bare WebKit host for the memory comparison in docs/performance.md, "Against WebKit".
// It opens each URL in its own WKWebView, one tab at a time, the newest in front, in a
// 1280 by 820 window placed off screen. It never activates and has no chrome of its own.
// Usage: WKBench <seconds per tab> <url>...
import AppKit
import WebKit

let args = CommandLine.arguments
let perTab = Double(args[1]) ?? 1.5
let urls = args.dropFirst(2).compactMap(URL.init(string:))

final class Delegate: NSObject, NSApplicationDelegate, WKNavigationDelegate {
    var window: NSWindow!
    var views: [WKWebView] = []
    let config = WKWebViewConfiguration()

    func applicationDidFinishLaunching(_ n: Notification) {
        window = NSWindow(contentRect: NSRect(x: -4000, y: -4000, width: 1280, height: 820),
                          styleMask: [.titled, .resizable], backing: .buffered, defer: false)
        window.setFrameOrigin(NSPoint(x: -4000, y: -4000))
        window.orderFrontRegardless()
        openNext(0)
    }

    func openNext(_ i: Int) {
        guard i < urls.count else { return }
        let view = WKWebView(frame: NSRect(x: 0, y: 0, width: 1280, height: 820), configuration: config)
        // The window is off screen. Keep the front tab drawing as if it were on screen,
        // so WebKit is not let off for being hidden.
        let occlusion = NSSelectorFromString("_setWindowOcclusionDetectionEnabled:")
        if view.responds(to: occlusion) { view.perform(occlusion, with: false) }
        view.navigationDelegate = self
        views.append(view)
        // The earlier tab leaves the window, as a background tab does.
        window.contentView = view
        view.load(URLRequest(url: urls[i]))
        DispatchQueue.main.asyncAfter(deadline: .now() + perTab) { self.openNext(i + 1) }
    }

    func webView(_ w: WKWebView, didFinish n: WKNavigation!) {
        log("loaded \(w.url?.absoluteString ?? "")")
    }

    func webView(_ w: WKWebView, didFailProvisionalNavigation n: WKNavigation!, withError e: Error) {
        log("failed \(w.url?.absoluteString ?? "") \(e)")
    }

    func log(_ line: String) {
        FileHandle.standardError.write((line + "\n").data(using: .utf8)!)
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let delegate = Delegate()
app.delegate = delegate
app.run()
