import AVFoundation
import Foundation

/// Which voice says the result.
enum Talk: String, CaseIterable, Identifiable {
    case kokoro, mac, fish
    var id: String { rawValue }
}

/// A natural voice made on this Mac by the Kokoro model. Its process is started
/// when a request begins and ends after a few idle minutes. It is a child of
/// this locked app, so it can't go online either.
@MainActor
final class Kokoro {
    static let folder = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Berkelium Dive/kokoro")
    private static var python: URL { folder.appendingPathComponent("bin/python") }
    static var volume: Float = 1 // Only the tests are silent.
    static var script: URL? = Bundle.main.url(forResource: "kokoro", withExtension: "py")
    static var voices: [String] {
        ((try? FileManager.default.contentsOfDirectory(atPath: folder.appendingPathComponent("model/voices").path)) ?? []).filter { $0.hasSuffix(".pt") }.map { String($0.dropLast(3)) }.sorted()
    }
    static var here: Bool { script != nil && FileManager.default.isExecutableFile(atPath: python.path) && !voices.isEmpty }
    /// "af_heart" is an American woman called Heart.
    static func name(_ voice: String) -> String {
        let parts = voice.split(separator: "_", maxSplits: 1).map(String.init)
        guard parts.count == 2, let land = parts[0].first else { return voice }
        let from = ["a": "American", "b": "British", "e": "Spanish", "f": "French", "h": "Hindi", "i": "Italian", "j": "Japanese", "p": "Brazilian", "z": "Chinese"][String(land)]
        return parts[1].capitalized + (from.map { ", \($0)" } ?? "")
    }

    /// Says it some other way: this voice failed before making a sound.
    var failed: (_ text: String, _ why: String) -> Void = { _, _ in }
    private var helper: Helper?
    private var saying: (id: Int, text: String, heard: Bool)?
    private var count = 0
    private var rest: Timer?, late: Timer?
    private let engine = AVAudioEngine(), player = AVAudioPlayerNode()
    private let format = AVAudioFormat(standardFormatWithSampleRate: 24000, channels: 1)!
    private var wired = false, waiting = 0, all = false

    /// Loading takes a few seconds, so it begins with the request.
    func warm(_ voice: String) {
        rest?.invalidate()
        rest = .scheduledTimer(withTimeInterval: 240, repeats: false) { [weak self] _ in MainActor.assumeIsolated { self?.quit() } }
        guard helper?.running != true, Kokoro.here, let script = Kokoro.script else { return }
        let h = Helper()
        h.heard = { [weak self] e in self?.heard(e) }
        h.launch(Kokoro.python, ["-I", "-B", script.path, Kokoro.folder.appendingPathComponent("model").path, voice])
        helper = h
    }
    func quit() {
        stop()
        helper?.quit()
        helper = nil
    }
    func say(_ text: String, _ voice: String) {
        stop()
        warm(voice)
        count += 1
        saying = (count, text, false)
        guard let helper, helper.running else { return give("Kokoro couldn’t start.") }
        helper.send(["say": text, "voice": voice, "id": count])
        // Enough to load from a cold start. After that the Mac's voice is better than silence.
        late = .scheduledTimer(withTimeInterval: 15, repeats: false) { [weak self] _ in MainActor.assumeIsolated { self?.give("Kokoro took too long.") } }
    }
    func stop() {
        late?.invalidate()
        if saying != nil { helper?.send(["stop": true]) }
        saying = nil
        quiet()
    }
    private func quiet() {
        guard wired else { return }
        player.stop()
        engine.stop()
        waiting = 0
        all = false
    }
    private func give(_ why: String) {
        guard let s = saying, !s.heard else { return }
        stop()
        failed(s.text, why)
    }
    private func heard(_ e: [String: Any]) {
        let id = e["id"] as? Int
        switch e["event"] as? String {
        case "sound":
            guard id == saying?.id, let data = Data(base64Encoded: e["pcm"] as? String ?? "") else { return }
            play(data)
        case "said" where id == saying?.id:
            all = true
            if waiting == 0 { end() }
        case "failed" where id == 0 || id == saying?.id: give(e["why"] as? String ?? "")
        default: break
        }
    }
    private func play(_ data: Data) {
        let n = data.count / 2
        guard n > 0, let b = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(n)), let out = b.floatChannelData?[0] else { return }
        data.withUnsafeBytes { raw in for i in 0..<n { out[i] = Float(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))) / 32768 } }
        b.frameLength = AVAudioFrameCount(n)
        if !wired {
            engine.attach(player)
            engine.connect(player, to: engine.mainMixerNode, format: format)
            wired = true
        }
        if !engine.isRunning {
            do { try engine.start() } catch { return give("No speaker is available.") }
            player.volume = Kokoro.volume
            player.play()
        }
        late?.invalidate()
        saying?.heard = true
        waiting += 1
        let mine = saying?.id
        player.scheduleBuffer(b, completionCallbackType: .dataPlayedBack) { [weak self] _ in
            DispatchQueue.main.async { MainActor.assumeIsolated {
                guard let self, mine == self.saying?.id else { return }
                self.waiting -= 1
                if self.all, self.waiting == 0 { self.end() }
            } }
        }
    }
    private func end() {
        saying = nil
        late?.invalidate()
        quiet()
    }
}
