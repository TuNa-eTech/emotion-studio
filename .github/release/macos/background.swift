// Finder draws the real app and Applications icons, labels and selection.
import AppKit

let canvas = NSRect(x: 0, y: 0, width: 620, height: 360)
let ink = NSColor(srgbRed: 0.055, green: 0.126, blue: 0.16, alpha: 1)
let muted = NSColor(srgbRed: 0.24, green: 0.32, blue: 0.36, alpha: 1)
let paper = NSColor(srgbRed: 0.975, green: 0.988, blue: 0.988, alpha: 1)
let mint = NSColor(srgbRed: 0.27, green: 0.88, blue: 0.72, alpha: 1)
let sky = NSColor(srgbRed: 0.24, green: 0.72, blue: 0.98, alpha: 1)
let teal = NSColor(srgbRed: 0.0, green: 0.5, blue: 0.43, alpha: 1)

func caption(_ text: String, y: CGFloat, size: CGFloat, weight: NSFont.Weight, color: NSColor) {
    let attrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: size, weight: weight), .foregroundColor: color
    ]
    let width = text.size(withAttributes: attrs).width
    precondition(width < canvas.width - 48)
    text.draw(at: NSPoint(x: round((canvas.width - width) / 2), y: y), withAttributes: attrs)
}

func draw() {
    paper.setFill()
    canvas.fill()
    // A pair of curved ribbons leaves the central drag path clear.
    for (color, x, y) in [(mint, -80, 36), (sky, 515, -136)] {
        for i in 0..<18 {
            let inset = CGFloat(i) * 4
            let ring = NSRect(x: x, y: y, width: 265, height: 473).insetBy(dx: inset, dy: inset)
            color.withAlphaComponent(0.07 + CGFloat(i) * 0.005).setStroke()
            let path = NSBezierPath(ovalIn: ring)
            path.lineWidth = 1.4
            path.stroke()
        }
    }
    caption("Install Emotion Studio", y: 296, size: 29, weight: .bold, color: ink)
    caption("Drag the app to Applications.", y: 264, size: 17, weight: .regular, color: muted)
    let arrow = NSBezierPath()
    arrow.lineWidth = 5
    arrow.lineCapStyle = .round
    arrow.lineJoinStyle = .round
    arrow.move(to: NSPoint(x: 260, y: 190))
    arrow.line(to: NSPoint(x: 360, y: 190))
    arrow.move(to: NSPoint(x: 343, y: 207))
    arrow.line(to: NSPoint(x: 360, y: 190))
    arrow.line(to: NSPoint(x: 343, y: 173))
    teal.setStroke()
    arrow.stroke()
    caption("Once copied, open Emotion Studio from Applications.",
            y: 60, size: 14, weight: .regular, color: muted)
}

for scale in [1, 2] {
    let image = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 620 * scale,
        pixelsHigh: 360 * scale, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
        isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    image.size = canvas.size
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: image)
    draw()
    NSGraphicsContext.restoreGraphicsState()
    let name = scale == 1 ? "install.png" : "install@2x.png"
    let target = URL(fileURLWithPath: CommandLine.arguments[1]).appendingPathComponent(name)
    try image.representation(using: .png, properties: [:])!.write(to: target)
}
