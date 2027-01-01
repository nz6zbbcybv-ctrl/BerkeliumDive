// Films only one app's windows, never the rest of the screen, until stdin closes.
//   film BUNDLE_ID OUTPUT.mp4
import AVFoundation
import ScreenCaptureKit

final class Film: NSObject, SCStreamOutput, SCStreamDelegate {
    let writer: AVAssetWriter, input: AVAssetWriterInput
    var began = false, frames = 0
    init(_ url: URL, _ w: Int, _ h: Int) throws {
        writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        input = AVAssetWriterInput(mediaType: .video, outputSettings: [AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: w, AVVideoHeightKey: h, AVVideoCompressionPropertiesKey: [AVVideoAverageBitRateKey: 6_000_000]])
        input.expectsMediaDataInRealTime = true
        writer.add(input)
        writer.movieFragmentInterval = CMTime(seconds: 10, preferredTimescale: 600) // Survives being cut off.
        writer.startWriting()
    }
    func stream(_ s: SCStream, didOutputSampleBuffer b: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, b.isValid, let a = CMSampleBufferGetSampleAttachmentsArray(b, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]], a.first?[.status] as? Int == SCFrameStatus.complete.rawValue else { return }
        if !began { began = true; writer.startSession(atSourceTime: b.presentationTimeStamp); print("began \(Date().timeIntervalSince1970)"); fflush(stdout) }
        if input.isReadyForMoreMediaData { input.append(b); frames += 1 }
    }
    func stream(_ s: SCStream, didStopWithError e: Error) { FileHandle.standardError.write(Data("stopped: \(e)\n".utf8)) }
}
let id = CommandLine.arguments[1], out = URL(fileURLWithPath: CommandLine.arguments[2])
try? FileManager.default.removeItem(at: out)
Task {
    do {
        let c = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        guard let app = c.applications.first(where: { $0.bundleIdentifier == id }) else { print("not running"); exit(1) }
        let biggest = c.windows.filter { $0.owningApplication?.bundleIdentifier == id }.max { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }
        guard let display = c.displays.first(where: { biggest == nil || $0.frame.intersects(biggest!.frame) }) else { exit(1) }
        let setup = SCStreamConfiguration(), f = min(1, 1920 / Double(display.width))
        setup.width = Int(Double(display.width) * f) / 2 * 2
        setup.height = Int(Double(display.height) * f) / 2 * 2
        setup.minimumFrameInterval = CMTime(value: 1, timescale: 30)
        setup.capturesAudio = false
        let film = try Film(out, setup.width, setup.height)
        let stream = SCStream(filter: SCContentFilter(display: display, including: [app], exceptingWindows: []), configuration: setup, delegate: film)
        try stream.addStreamOutput(film, type: .screen, sampleHandlerQueue: DispatchQueue(label: "film"))
        try await stream.startCapture()
        while readLine() != nil {}
        try await stream.stopCapture()
        film.input.markAsFinished()
        await film.writer.finishWriting()
        print("frames \(film.frames)"); exit(0)
    } catch { print("failed: \(error)"); exit(1) }
}
RunLoop.main.run()
