// Draws made-up apps whose controls have no names, and writes where each control
// is. For measuring whether a model can find them.   draw OUTPUT_FOLDER
import AppKit

struct Target: Encodable { let scene, ask: String; let x, y, w, h: Double }
var targets: [Target] = []
let out = CommandLine.arguments[1]
let W = 1280.0, H = 800.0

func scene(_ name: String, _ back: NSColor, _ body: (_ icon: (String, Double, Double, Double, NSColor, String?) -> Void, _ box: (Double, Double, Double, Double, NSColor, Double, String?) -> Void, _ words: (String, Double, Double, Double, NSColor) -> Void) -> Void) {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(W), pixelsHigh: Int(H), bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    back.setFill(); NSRect(x: 0, y: 0, width: W, height: H).fill()
    func note(_ ask: String?, _ x: Double, _ y: Double, _ w: Double, _ h: Double) { if let ask { targets.append(Target(scene: name, ask: ask, x: x, y: y, w: w, h: h)) } }
    body({ symbol, x, y, s, color, ask in
        let c = NSImage.SymbolConfiguration(pointSize: s * 0.7, weight: .medium).applying(.init(paletteColors: [color]))
        guard let i = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?.withSymbolConfiguration(c) else { fatalError(symbol) }
        i.draw(in: NSRect(x: x + (s - i.size.width) / 2, y: H - y - s + (s - i.size.height) / 2, width: i.size.width, height: i.size.height))
        note(ask, x, y, s, s)
    }, { x, y, w, h, color, r, ask in
        color.setFill(); NSBezierPath(roundedRect: NSRect(x: x, y: H - y - h, width: w, height: h), xRadius: r, yRadius: r).fill()
        note(ask, x, y, w, h)
    }, { t, x, y, s, color in
        (t as NSString).draw(at: NSPoint(x: x, y: H - y - s * 1.2), withAttributes: [.font: NSFont.systemFont(ofSize: s), .foregroundColor: color])
    })
    NSGraphicsContext.restoreGraphicsState()
    var rgb = Data(capacity: Int(W * H) * 3)
    for y in 0..<Int(H) { for x in 0..<Int(W) { let p = rep.bitmapData! + y * rep.bytesPerRow + x * 4; rgb.append(contentsOf: [p[0], p[1], p[2]]) } }
    try! rgb.write(to: URL(fileURLWithPath: "\(out)/\(name).rgb")) // For the app's own test, which reads plain pixels.
    try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: "\(out)/\(name).png"))
}
func g(_ v: Double) -> NSColor { NSColor(white: v, alpha: 1) }

scene("design", g(0.16)) { icon, box, words in
    box(0, 0, 1280, 44, g(0.22), 0, nil); box(0, 44, 52, 756, g(0.22), 0, nil); box(1040, 44, 240, 756, g(0.22), 0, nil)
    for (n, (s, a)) in [("cursorarrow", nil), ("scissors", "the scissors tool"), ("paintbrush", "the paintbrush tool"), ("eraser", "the eraser"), ("eyedropper", "the eyedropper, to pick a colour"), ("textformat", "the text tool"), ("crop", "the crop tool"), ("hand.raised", "the hand tool, to move around")].enumerated() as EnumeratedSequence<[(String, String?)]> { icon(s, 12, 60 + Double(n) * 42, 28, g(0.85), a) }
    icon("arrow.uturn.backward", 1060, 9, 26, g(0.85), "undo"); icon("arrow.uturn.forward", 1096, 9, 26, g(0.85), "redo"); icon("square.and.arrow.up", 1236, 9, 26, g(0.85), "the export button")
    box(200, 140, 620, 480, .white, 0, nil); box(280, 220, 160, 160, .systemRed, 0, "the red square on the canvas"); box(520, 260, 150, 150, .systemBlue, 75, "the blue circle on the canvas"); box(360, 450, 260, 60, .systemGreen, 30, "the green pill shape")
    for n in 0..<4 { box(1052, 90 + Double(n) * 46, 216, 40, g(0.28), 6, nil); icon(n == 2 ? "eye.slash" : "eye", 1060, 97 + Double(n) * 46, 24, g(0.8), n == 2 ? "the hidden layer's crossed-out eye" : nil); icon("lock", 1236, 97 + Double(n) * 46, 24, g(0.6), n == 0 ? "the padlock on the top layer" : nil) }
}
scene("player", g(0.07)) { icon, box, words in
    box(80, 90, 420, 420, .systemPurple, 12, nil); icon("music.note", 190, 200, 200, .white, nil)
    for (n, s) in ["shuffle", "backward.fill", "pause.fill", "forward.fill", "repeat"].enumerated() { icon(s, 470 + Double(n) * 70, 690, 44, .white, ["turn on shuffle", "go to the previous song", "pause the music", "skip to the next song", "repeat"][n]) }
    box(300, 650, 680, 5, g(0.35), 2, nil); box(300, 650, 240, 5, .white, 2, nil)
    icon("speaker.slash.fill", 1060, 694, 36, g(0.8), "mute"); icon("heart", 540, 120, 36, .systemPink, "like this song"); icon("list.bullet", 1130, 694, 36, g(0.8), "the queue"); icon("gearshape", 1220, 24, 32, g(0.8), "settings")
}
scene("game", .systemTeal) { icon, box, words in
    box(0, 620, 1280, 180, .brown, 0, nil); icon("figure.walk", 300, 500, 120, .black, nil)
    icon("star.fill", 760, 320, 50, .systemYellow, "the star"); icon("flag.fill", 1120, 500, 110, .systemRed, "the red flag"); icon("key.fill", 560, 480, 50, .systemOrange, "the key"); icon("tree.fill", 880, 440, 180, .systemGreen, "the tree")
    icon("pause.circle.fill", 1206, 20, 54, .white, "pause the game"); icon("map.fill", 24, 20, 48, .white, "the map"); for n in 0..<3 { icon("heart.fill", 560 + Double(n) * 46, 20, 40, .systemRed, nil) }
    box(480, 700, 320, 80, g(0.2), 10, nil); icon("hammer.fill", 496, 712, 54, g(0.9), "the hammer in the inventory"); icon("bolt.fill", 576, 712, 54, .systemYellow, nil); icon("cross.vial.fill", 656, 712, 54, .systemPink, "the potion"); icon("shield.fill", 736, 712, 54, .systemBlue, "the shield")
}
scene("chart", .white) { icon, box, words in
    let c: [NSColor] = [.systemBlue, .systemOrange, .systemGreen, .systemPurple, .systemRed]
    for (n, h) in [180.0, 420, 260, 90, 330].enumerated() { box(180 + Double(n) * 170, 660 - h, 100, h, c[n], 4, ["", "the tallest bar", "the green bar", "the shortest bar", ""][n].isEmpty ? nil : ["", "the tallest bar", "the green bar", "the shortest bar", ""][n]) }
    box(140, 660, 900, 3, g(0.3), 0, nil); icon("plus.magnifyingglass", 1130, 90, 34, g(0.2), "zoom in"); icon("minus.magnifyingglass", 1180, 90, 34, g(0.2), "zoom out"); icon("printer", 1130, 30, 34, g(0.2), "print"); icon("calendar", 1180, 30, 34, g(0.2), "choose dates"); icon("trash", 1230, 30, 34, g(0.2), "the bin icon")
}
scene("video", g(0.12)) { icon, box, words in
    box(320, 60, 720, 405, .black, 0, nil); icon("mountain.2.fill", 560, 160, 220, g(0.5), nil)
    icon("play.fill", 660, 480, 34, .white, "play the video"); icon("backward.end.fill", 600, 480, 34, .white, "jump to the start"); icon("camera.fill", 1000, 480, 30, g(0.8), "take a still picture"); icon("arrow.up.left.and.arrow.down.right", 1050, 480, 30, g(0.8), "full screen")
    for (r, c) in [NSColor.systemBlue, .systemPurple, .systemGreen].enumerated() { icon(["film", "textformat", "waveform"][r], 20, 560 + Double(r) * 70, 34, g(0.8), nil); for k in 0..<3 { box(80 + Double(k) * 330 + Double(r) * 40, 556 + Double(r) * 70, 290, 50, c, 6, r == 1 && k == 1 ? "the middle purple clip" : r == 2 && k == 0 ? "the first green clip" : nil) } }
    box(520, 540, 3, 230, .systemRed, 0, nil); icon("mic.fill", 1200, 480, 34, g(0.8), "record my voice")
}
try! JSONEncoder().encode(targets).write(to: URL(fileURLWithPath: "\(out)/targets.json"))
print(targets.count, "targets")
