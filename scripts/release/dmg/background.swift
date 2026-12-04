import AppKit
import Foundation

// Draws the disk image background, a sheet of paper that retells the mark.
//
// The app sits in a solid `wash` circle (you) and Applications in an open `rule` ring
// (your agent). The ring leaves a gap where it crosses the solid circle, as the mark does.
// The arrow runs through the lens where they meet, an ink stroke with a dotted accent
// stroke riding beside it. Below, one line in the serif, and the agent's reply in mono.
// The mark and wordmark sit top left, the version and commit bottom right.
//
// Sizes are in points, in top-left coordinates. Finder backgrounds are static.
//
// Usage: background <scale> <out.png> [version] [commit]
// The make-dmg script asks for 1x and 2x. Keep the icon positions in step with it.

let args = CommandLine.arguments
guard args.count >= 3, let scale = Double(args[1]) else {
    FileHandle.standardError.write(Data("usage: background <scale> <out.png> [version] [commit]\n".utf8))
    exit(2)
}
let outPath = args[2]
let version = args.count > 3 ? args[3] : ""
let commit = args.count > 4 ? args[4] : ""

let size = NSSize(width: 660, height: 420)
let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil,
    pixelsWide: Int(size.width * scale),
    pixelsHigh: Int(size.height * scale),
    bitsPerSample: 8,
    samplesPerPixel: 4,
    hasAlpha: true,
    isPlanar: false,
    colorSpaceName: .deviceRGB,
    bytesPerRow: 0,
    bitsPerPixel: 0
)!
rep.size = size

func color(_ hex: UInt32) -> NSColor {
    NSColor(
        srgbRed: CGFloat((hex >> 16) & 0xFF) / 255,
        green: CGFloat((hex >> 8) & 0xFF) / 255,
        blue: CGFloat(hex & 0xFF) / 255,
        alpha: 1
    )
}

// Brand tokens, light appearance. Finder draws the background as is, in both themes.
let paper = color(0xF4F1EA)
let wash = color(0xECE8DF)
let rule = color(0xE2DDD2)
let ink = color(0x22201C)
let ink2 = color(0x6B665D)
let ink3 = color(0x857F74)
// The default agent accent, ink blue. Only the agent's parts use it.
let accent = color(0x3A5BB8)

// The app's bundled faces, so the art matches the app on a Mac without them installed.
// make-dmg-macos.sh runs this from the repo root.
for file in ["Geist-Regular.ttf", "GeistMono-Regular.ttf"] {
    let url = URL(fileURLWithPath: "apps/tandem-shell/bundle/Fonts/\(file)")
    CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
}

func font(_ names: [String], _ size: CGFloat, fallback: NSFont) -> NSFont {
    for name in names {
        if let f = NSFont(name: name, size: size) { return f }
    }
    return fallback
}
let serif = font(["Newsreader", "Georgia"], 26, fallback: NSFont.systemFont(ofSize: 26))
let sans = font(
    ["Geist", "Geist-Regular"], 15,
    fallback: NSFont.systemFont(ofSize: 15, weight: .medium))
func mono(_ size: CGFloat) -> NSFont {
    font(
        ["Geist Mono", "GeistMono-Regular"], size,
        fallback: NSFont.monospacedSystemFont(ofSize: size, weight: .regular))
}

NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)

paper.setFill()
NSBezierPath(rect: NSRect(origin: .zero, size: size)).fill()

// AppKit puts the origin at the bottom left. Design in top-left coordinates.
func y(_ top: CGFloat) -> CGFloat { size.height - top }

func circle(_ cx: CGFloat, _ cy: CGFloat, _ r: CGFloat) -> NSBezierPath {
    NSBezierPath(ovalIn: NSRect(x: cx - r, y: y(cy) - r, width: r * 2, height: r * 2))
}

func drawText(_ text: String, _ attrs: [NSAttributedString.Key: Any], x: CGFloat, top: CGFloat) {
    let s = (text as NSString).size(withAttributes: attrs)
    (text as NSString).draw(
        in: NSRect(x: x, y: y(top) - s.height, width: s.width, height: s.height),
        withAttributes: attrs)
}

func textWidth(_ text: String, _ attrs: [NSAttributedString.Key: Any]) -> CGFloat {
    (text as NSString).size(withAttributes: attrs).width
}

// Icon centers. make-dmg-macos.sh places the icons at the same points.
let appX: CGFloat = 210
let appsX: CGFloat = 450
let iconY: CGFloat = 168
let radius: CGFloat = 140

// The mark, enlarged. The solid circle holds the app, the open ring holds Applications.
let solid = circle(appX, iconY, radius)
wash.setFill()
solid.fill()

let ring = circle(appsX, iconY, radius)
ring.lineWidth = 1
// Outside the solid circle the ring is a hairline.
NSGraphicsContext.saveGraphicsState()
let outside = NSBezierPath(rect: NSRect(origin: .zero, size: size))
outside.append(solid)
outside.windingRule = .evenOdd
outside.addClip()
rule.setStroke()
ring.stroke()
NSGraphicsContext.restoreGraphicsState()
// Inside it the ring cuts a paper gap, so both shapes read.
NSGraphicsContext.saveGraphicsState()
solid.addClip()
let gap = circle(appsX, iconY, radius)
gap.lineWidth = 2
paper.setStroke()
gap.stroke()
NSGraphicsContext.restoreGraphicsState()

// The arrow crosses the lens where the two circles meet. Your stroke is ink. The agent
// rides beside it as a dotted accent stroke that starts a beat later.
let arrowStart: CGFloat = 296
let arrowEnd: CGFloat = 366
let you = NSBezierPath()
you.move(to: NSPoint(x: arrowStart, y: y(iconY - 3)))
you.line(to: NSPoint(x: arrowEnd, y: y(iconY - 3)))
you.move(to: NSPoint(x: arrowEnd - 8, y: y(iconY - 9)))
you.line(to: NSPoint(x: arrowEnd, y: y(iconY - 3)))
you.line(to: NSPoint(x: arrowEnd - 8, y: y(iconY + 3)))
you.lineWidth = 1.5
you.lineCapStyle = .round
you.lineJoinStyle = .round
ink.setStroke()
you.stroke()

let agent = NSBezierPath()
agent.move(to: NSPoint(x: arrowStart + 10, y: y(iconY + 5)))
agent.line(to: NSPoint(x: arrowEnd - 14, y: y(iconY + 5)))
agent.lineWidth = 1.5
agent.lineCapStyle = .round
agent.setLineDash([0, 5], count: 2, phase: 0)
accent.setStroke()
agent.stroke()

// The mark and wordmark, small, top left. Clear space is half the mark's height.
let markH: CGFloat = 14
let markR = markH / 2
let markTop: CGFloat = 24
let markLeft: CGFloat = 24
let markCy = markTop + markR
let left = circle(markLeft + markR, markCy, markR)
let rightCx = markLeft + markR + markR * 1.3
let mark = NSBezierPath()
mark.append(left)
mark.append(circle(rightCx, markCy, markR))
mark.append(circle(rightCx, markCy, markR * 0.788))
mark.windingRule = .evenOdd
ink.setFill()
mark.fill()
let wordAttrs: [NSAttributedString.Key: Any] = [.font: sans, .foregroundColor: ink]
let wordTop = markCy - (sans.ascender + abs(sans.descender)) / 2 - 1
drawText("tandem", wordAttrs, x: rightCx + markR + 7, top: wordTop)

// One line in the serif the brand keeps for quiet moments.
let headline = "Drag tandem to Applications."
let headAttrs: [NSAttributedString.Key: Any] = [.font: serif, .foregroundColor: ink]
drawText(headline, headAttrs, x: (size.width - textWidth(headline, headAttrs)) / 2, top: 324)

// The agent answers in its own voice: mono, in the accent, after its working dot.
let reply = "I'll meet you there."
let replyFont = mono(12)
let replyAttrs: [NSAttributedString.Key: Any] = [.font: replyFont, .foregroundColor: accent]
let dot: CGFloat = 6
let dotGap: CGFloat = 8
let replyW = dot + dotGap + textWidth(reply, replyAttrs)
let replyLeft = (size.width - replyW) / 2
let replyTop: CGFloat = 366
let replyH = replyFont.ascender + abs(replyFont.descender)
accent.setFill()
NSBezierPath(
    ovalIn: NSRect(
        x: replyLeft, y: y(replyTop + replyH / 2) - dot / 2, width: dot, height: dot)
).fill()
drawText(reply, replyAttrs, x: replyLeft + dot + dotGap, top: replyTop)

// The version and commit, quietly, bottom right.
let stamp = [version, commit].filter { !$0.isEmpty }.joined(separator: " · ")
if !stamp.isEmpty {
    let stampAttrs: [NSAttributedString.Key: Any] = [.font: mono(10), .foregroundColor: ink3]
    drawText(stamp, stampAttrs, x: size.width - 24 - textWidth(stamp, stampAttrs), top: 396)
}

NSGraphicsContext.restoreGraphicsState()

guard let png = rep.representation(using: .png, properties: [:]) else {
    FileHandle.standardError.write(Data("could not encode png\n".utf8))
    exit(1)
}
try png.write(to: URL(fileURLWithPath: outPath))
