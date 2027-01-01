// Films only one app's windows, never the rest of the screen, until stdin closes.
// macOS 15 or later.   film BUNDLE_ID OUTPUT.mp4
import AVFoundation
import ScreenCaptureKit

final class Film: NSObject, SCStreamDelegate, SCRecordingOutputDelegate, SCStreamOutput {
    func say(_ s: String) { print(s, Date().timeIntervalSince1970); fflush(stdout) }
    func recordingOutputDidStartRecording(_ r: SCRecordingOutput) { say("began") }
    func recordingOutputDidFinishRecording(_ r: SCRecordingOutput) { say("finished"); exit(0) }
    func recordingOutput(_ r: SCRecordingOutput, didFailWithError e: Error) { say("failed \(e)"); exit(1) }
    func stream(_ s: SCStream, didStopWithError e: Error) { say("stopped \(e)") }
    func stream(_ s: SCStream, didOutputSampleBuffer b: CMSampleBuffer, of type: SCStreamOutputType) {}
}
let id = CommandLine.arguments[1], out = URL(fileURLWithPath: CommandLine.arguments[2]), film = Film()
var keep: [Any] = []
try? FileManager.default.removeItem(at: out)
Task {
    do {
        let c = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: false)
        guard let app = c.applications.first(where: { $0.bundleIdentifier == id }), let display = c.displays.first else { print("not running"); exit(1) }
        let setup = SCStreamConfiguration(), f = min(1, 1920 / Double(display.width))
        setup.width = Int(Double(display.width) * f) / 2 * 2
        setup.height = Int(Double(display.height) * f) / 2 * 2
        setup.scalesToFit = true
        setup.minimumFrameInterval = CMTime(value: 1, timescale: 30)
        let stream = SCStream(filter: SCContentFilter(display: display, including: [app], exceptingWindows: []), configuration: setup, delegate: film)
        let how = SCRecordingOutputConfiguration()
        how.outputURL = out
        how.videoCodecType = .hevc
        how.outputFileType = .mp4
        let record = SCRecordingOutput(configuration: how, delegate: film)
        try stream.addRecordingOutput(record)
        try stream.addStreamOutput(film, type: .screen, sampleHandlerQueue: .global())
        keep = [stream, record]
        try await stream.startCapture()
        DispatchQueue.global().async { while readLine() != nil {}; Task { try? await stream.stopCapture(); try? await Task.sleep(nanoseconds: 6_000_000_000); exit(0) } }
    } catch { print("failed: \(error)"); exit(1) }
}
RunLoop.main.run()
