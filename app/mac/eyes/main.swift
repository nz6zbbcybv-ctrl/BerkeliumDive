// Reads the words in one app's front window, for apps that don't describe
// their own controls. The picture stays in memory, is never written anywhere,
// and is gone when this program ends a moment later. The caller has already cut
// it off from the internet.
//   berkelium-eyes PID [picture]   without the words if only the picture is
//                          wanted, which is quicker. Prints {"words":[{"text":…,"x":…,"y":…,"w":…,"h":…}],
//                          "w":…,"h":…,"rgb":…,"at":[x,y,w,h]} in screen points
import AppKit
import ScreenCaptureKit
import Vision

//   berkelium-eyes warm    gets macOS's text reader ready. Looks at nothing.
func fail(_ why: String) -> Never { FileHandle.standardError.write(Data((why + "\n").utf8)); exit(1) }
if CommandLine.arguments.dropFirst().first == "warm" {
    // The first read after installing can take half a minute.
    let c = CGContext(data: nil, width: 400, height: 80, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    c.setFillColor(CGColor(gray: 1, alpha: 1))
    c.fill([CGRect(x: 0, y: 0, width: 400, height: 80)])
    NSGraphicsContext.current = NSGraphicsContext(cgContext: c, flipped: false)
    ("Getting ready" as NSString).draw(at: NSPoint(x: 20, y: 20), withAttributes: [.font: NSFont.systemFont(ofSize: 32)])
    let read = VNRecognizeTextRequest()
    read.recognitionLevel = .accurate
    read.usesLanguageCorrection = false
    try? VNImageRequestHandler(cgImage: c.makeImage()!).perform([read])
    print(read.results?.first?.topCandidates(1).first?.string ?? "nothing")
    exit(0)
}
guard CommandLine.arguments.count >= 2, let pid = Int32(CommandLine.arguments[1]) else { fail("usage: berkelium-eyes PID") }
guard CGPreflightScreenCaptureAccess() else { fail("Screen recording is not allowed.") }

struct Words: Encodable { let text: String; let x, y, w, h: Double }
struct Answer: Encodable { let words: [Words]; let w, h: Int; let rgb: String; let at: [Double] }

/// The picture at a size a local model can look at, three bytes a pixel.
func small(_ p: CGImage, most: Int = 1600) -> (Int, Int, Data)? {
    let f = min(1, Double(most) / Double(max(p.width, p.height))), w = max(1, Int(Double(p.width) * f)), h = max(1, Int(Double(p.height) * f))
    var four = [UInt8](repeating: 0, count: w * h * 4)
    guard let c = CGContext(data: &four, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return nil }
    c.interpolationQuality = .high
    c.draw(p, in: CGRect(x: 0, y: 0, width: w, height: h))
    var three = Data(count: w * h * 3)
    three.withUnsafeMutableBytes { out in for i in 0..<(w * h) { out[i * 3] = four[i * 4]; out[i * 3 + 1] = four[i * 4 + 1]; out[i * 3 + 2] = four[i * 4 + 2] } }
    return (w, h, three)
}

// The front window comes first in the system's own list.
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
let mine = list.first { ($0["kCGWindowOwnerPID"] as? Int32) == pid && (0...101).contains($0["kCGWindowLayer"] as? Int ?? -1) && // Some apps keep dialogs and menus above the rest.
    (($0["kCGWindowBounds"] as? [String: Double])?["Height"] ?? 0) > 60 }
guard let number = mine?["kCGWindowNumber"] as? UInt32 else { fail("No window to read.") }

Task {
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        guard let window = content.windows.first(where: { $0.windowID == number }) else { fail("No window to read.") }
        // Only this window: whatever overlaps it is not in the picture.
        let filter = SCContentFilter(desktopIndependentWindow: window)
        let setup = SCStreamConfiguration()
        // Never more pixels than the screen has: macOS would leave the rest
        // blank, and every place in the picture would be wrong.
        let scale = min(CGFloat(filter.pointPixelScale), 2600 / max(window.frame.width, 1))
        setup.width = Int(window.frame.width * scale)
        setup.height = Int(window.frame.height * scale)
        setup.showsCursor = false
        setup.ignoreShadowsSingleWindow = true
        let picture = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: setup)
        let read = VNRecognizeTextRequest()
        read.recognitionLevel = .accurate
        read.usesLanguageCorrection = false // It would "correct" names.
        if !CommandLine.arguments.contains("picture") { try VNImageRequestHandler(cgImage: picture).perform([read]) }
        let f = window.frame
        let words = (read.results ?? []).compactMap { r -> Words? in
            guard let best = r.topCandidates(1).first, best.confidence > 0.3 else { return nil }
            let b = r.boundingBox // From the bottom left, as fractions.
            return Words(text: best.string, x: f.minX + b.minX * f.width, y: f.minY + (1 - b.maxY) * f.height, w: b.width * f.width, h: b.height * f.height)
        }
        guard let (w, h, rgb) = small(picture) else { fail("No room for the picture.") }
        FileHandle.standardOutput.write(try JSONEncoder().encode(Answer(words: words, w: w, h: h, rgb: rgb.base64EncodedString(), at: [f.minX, f.minY, f.width, f.height])))
        exit(0)
    } catch { fail(error.localizedDescription) }
}
RunLoop.main.run()
