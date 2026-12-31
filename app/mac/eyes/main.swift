// Reads the words in one app's front window, for apps that don't describe
// their own controls. The picture stays in memory, is never written anywhere,
// and is gone when this program ends a moment later. The caller has already cut
// it off from the internet.
//   berkelium-eyes PID     prints [{"text":…,"x":…,"y":…,"w":…,"h":…}] in screen points
import AppKit
import ScreenCaptureKit
import Vision

func fail(_ why: String) -> Never { FileHandle.standardError.write(Data((why + "\n").utf8)); exit(1) }
guard CommandLine.arguments.count == 2, let pid = Int32(CommandLine.arguments[1]) else { fail("usage: berkelium-eyes PID") }
guard CGPreflightScreenCaptureAccess() else { fail("Screen recording is not allowed.") }

struct Words: Encodable { let text: String; let x, y, w, h: Double }

// The front window comes first in the system's own list.
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
let mine = list.first { ($0["kCGWindowOwnerPID"] as? Int32) == pid && ($0["kCGWindowLayer"] as? Int) == 0 && (($0["kCGWindowBounds"] as? [String: Double])?["Height"] ?? 0) > 60 }
guard let number = mine?["kCGWindowNumber"] as? UInt32 else { fail("No window to read.") }

Task {
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        guard let window = content.windows.first(where: { $0.windowID == number }) else { fail("No window to read.") }
        // Only this window: whatever overlaps it is not in the picture.
        let filter = SCContentFilter(desktopIndependentWindow: window)
        let setup = SCStreamConfiguration()
        let scale = min(2, 2600 / max(window.frame.width, 1))
        setup.width = Int(window.frame.width * scale)
        setup.height = Int(window.frame.height * scale)
        setup.showsCursor = false
        setup.ignoreShadowsSingleWindow = true
        let picture = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: setup)
        let read = VNRecognizeTextRequest()
        read.recognitionLevel = .accurate
        read.usesLanguageCorrection = false // It would "correct" names.
        try VNImageRequestHandler(cgImage: picture).perform([read])
        let f = window.frame
        let words = (read.results ?? []).compactMap { r -> Words? in
            guard let best = r.topCandidates(1).first, best.confidence > 0.3 else { return nil }
            let b = r.boundingBox // From the bottom left, as fractions.
            return Words(text: best.string, x: f.minX + b.minX * f.width, y: f.minY + (1 - b.maxY) * f.height, w: b.width * f.width, h: b.height * f.height)
        }
        FileHandle.standardOutput.write(try JSONEncoder().encode(words))
        exit(0)
    } catch { fail(error.localizedDescription) }
}
RunLoop.main.run()
