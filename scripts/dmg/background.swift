import AppKit
import Foundation

// Draws the disk image background: warm paper, the mark's two circles as hairlines,
// a drag arrow, and one serif line. Sizes are in points, in top-left coordinates.
//
// Usage: background <scale> <out.png> [version]
// The make-dmg script asks for 1x and 2x, and passes the version for the footnote.

let args = CommandLine.arguments
guard args.count >= 3, let scale = Double(args[1]) else {
    FileHandle.standardError.write(Data("usage: background <scale> <out.png> [version]\n".utf8))
    exit(2)
}
let outPath = args[2]
let version = args.count > 3 ? args[3] : ""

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

// Brand tokens, light appearance.
let paper = color(0xF4F1EA)
let rule = color(0xE2DDD2)
let ink2 = color(0x6B665D)
let ink3 = color(0xA09A8E)

NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)

paper.setFill()
NSBezierPath(rect: NSRect(origin: .zero, size: size)).fill()

// AppKit puts the origin at the bottom left. Design in top-left coordinates.
func y(_ top: CGFloat) -> CGFloat { size.height - top }

let iconCenters = [CGFloat(185), CGFloat(475)]
let iconY: CGFloat = 178
let radius: CGFloat = 158

// The mark, enlarged to two hairlines. Each circle frames one icon.
rule.setStroke()
for center in iconCenters {
    let circle = NSBezierPath(
        ovalIn: NSRect(
            x: center - radius,
            y: y(iconY + radius),
            width: radius * 2,
            height: radius * 2
        )
    )
    circle.lineWidth = 1
    circle.stroke()
}

// A hairline arrow in the space between the icons.
let arrow = NSBezierPath()
arrow.move(to: NSPoint(x: 300, y: y(iconY)))
arrow.line(to: NSPoint(x: 360, y: y(iconY)))
arrow.lineWidth = 1.5
arrow.lineCapStyle = .round
ink2.setStroke()
arrow.stroke()

let head = NSBezierPath()
head.move(to: NSPoint(x: 351, y: y(iconY - 5)))
head.line(to: NSPoint(x: 360, y: y(iconY)))
head.line(to: NSPoint(x: 351, y: y(iconY + 5)))
head.lineWidth = 1.5
head.lineCapStyle = .round
head.lineJoinStyle = .round
head.stroke()

// One line, in the serif the brand uses for onboarding.
let text = "Drag tandem to Applications"
let font = NSFont(name: "Newsreader", size: 30) ?? NSFont(name: "Georgia", size: 30)!
let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: ink2]
let textSize = (text as NSString).size(withAttributes: attrs)
let textRect = NSRect(
    x: (size.width - textSize.width) / 2,
    y: y(348) - textSize.height,
    width: textSize.width,
    height: textSize.height
)
(text as NSString).draw(in: textRect, withAttributes: attrs)

// The version, as a footnote in the corner. Mono is the voice for code.
if !version.isEmpty {
    let mono = NSFont(name: "JetBrains Mono", size: 10)
        ?? NSFont.monospacedSystemFont(ofSize: 10, weight: .regular)
    let vattrs: [NSAttributedString.Key: Any] = [.font: mono, .foregroundColor: ink3]
    let vsize = (version as NSString).size(withAttributes: vattrs)
    let vrect = NSRect(
        x: size.width - 32 - vsize.width,
        y: y(400) - vsize.height,
        width: vsize.width,
        height: vsize.height
    )
    (version as NSString).draw(in: vrect, withAttributes: vattrs)
}

NSGraphicsContext.restoreGraphicsState()

guard let png = rep.representation(using: .png, properties: [:]) else {
    FileHandle.standardError.write(Data("could not encode png\n".utf8))
    exit(1)
}
try png.write(to: URL(fileURLWithPath: outPath))
