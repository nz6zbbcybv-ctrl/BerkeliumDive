// Speaks with Fish Audio. It is one of the few parts of Berkelium Dive that can
// go online, and it runs only if the person turned it on. It is given the words to
// say and nothing else: it can't read their files, write any, or start programs.
// It talks to one address and follows no redirects.
//   stdin   {"key":…,"model":…,"voice":…}   then {"say":…}, {"warm":true}, {"stop":true}
//   stdout  {"event":"started"|"ended"|"valid"}, {"event":"failed","why":…,"text":…}
import AVFoundation
import Foundation

@_silgen_name("sandbox_init_with_parameters")
private func sandboxInit(_ profile: UnsafePointer<CChar>, _ flags: UInt64, _ parameters: UnsafePointer<UnsafePointer<CChar>?>?, _ error: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>?) -> Int32

let home = NSHomeDirectory().replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
let profile = """
(version 1)(allow default)(deny network*)
(allow network-outbound (remote tcp "*:443") (literal "/private/var/run/mDNSResponder"))
(deny file-write* (subpath "/"))(allow file-write* (literal "/dev/null"))
(deny file-read-data (subpath "\(home)"))(deny file-read-data (subpath "/Volumes"))
(deny process-exec*)(deny process-fork)
"""
guard sandboxInit(profile, 0, nil, nil) == 0 else { exit(2) }

let base = "https://api.fish.audio"
let rate = 24000

func tell(_ event: String, _ more: [String: String] = [:]) {
    guard var line = try? JSONSerialization.data(withJSONObject: more.merging(["event": event]) { a, _ in a }) else { return }
    line.append(10)
    FileHandle.standardOutput.write(line)
}

/// Everything here runs on the main queue.
final class Talker: NSObject, URLSessionDataDelegate {
    private var key = "", model = "s3-pro-free", voice = ""
    private lazy var session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.urlCache = nil
        c.httpCookieStorage = nil
        // The free model can take a while to begin.
        c.timeoutIntervalForRequest = 20
        return URLSession(configuration: c, delegate: self, delegateQueue: .main)
    }()
    private let engine = AVAudioEngine(), player = AVAudioPlayerNode()
    private let format = AVAudioFormat(standardFormatWithSampleRate: Double(rate), channels: 1)!
    private var task: URLSessionDataTask?, text = "", status = 0
    private var held = Data(), problem = Data()
    private var waiting = 0, turn = 0, arrived = false, started = false

    override init() {
        super.init()
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: format)
    }

    func set(_ m: [String: Any]) {
        key = m["key"] as? String ?? ""
        model = m["model"] as? String ?? model
        voice = m["voice"] as? String ?? ""
    }

    /// Opens the connection early, and finds out whether the key works.
    func warm() {
        var r = URLRequest(url: URL(string: base + "/apikey/self")!)
        r.setValue("Bearer " + key, forHTTPHeaderField: "Authorization")
        session.dataTask(with: r) { data, response, error in
            let code = (response as? HTTPURLResponse)?.statusCode ?? 0
            if code == 200 { tell("valid") } else { tell("failed", ["why": Talker.reason(code, error, data ?? Data())]) }
        }.resume()
    }

    func say(_ words: String) {
        stop()
        text = words
        var r = URLRequest(url: URL(string: base + "/v1/tts")!)
        r.httpMethod = "POST"
        r.setValue("Bearer " + key, forHTTPHeaderField: "Authorization")
        r.setValue("application/json", forHTTPHeaderField: "Content-Type")
        r.setValue(model, forHTTPHeaderField: "model")
        var body: [String: Any] = ["text": words, "format": "pcm", "sample_rate": rate, "latency": "low"]
        if !voice.isEmpty { body["reference_id"] = voice }
        r.httpBody = try? JSONSerialization.data(withJSONObject: body)
        task = session.dataTask(with: r)
        task?.resume()
    }

    func stop() {
        turn += 1
        task?.cancel()
        task = nil
        player.stop()
        engine.stop()
        held = Data()
        problem = Data()
        waiting = 0
        status = 0
        arrived = false
        started = false
    }

    /// What Fish Audio itself said comes along, because it knows the reason best.
    private static func reason(_ code: Int, _ error: Error?, _ body: Data = Data()) -> String {
        let theirs = ((try? JSONSerialization.jsonObject(with: body)) as? [String: Any])?["message"] as? String ?? ""
        return plain(code, error) + (theirs.isEmpty ? "" : " It said: “\(theirs.prefix(160))”")
    }
    private static func plain(_ code: Int, _ error: Error?) -> String {
        if (error as? URLError)?.code == .timedOut { return "Fish Audio took too long to answer." }
        switch code {
        case 401: return "Fish Audio didn’t accept the key."
        case 402: return "Fish Audio wants credit on this account."
        case 403: return "This Fish Audio key isn’t allowed to make speech."
        case 429: return "Fish Audio is getting too many requests right now."
        case 400: return "Fish Audio refused the request. Check the voice ID."
        case 0: return "Fish Audio can’t be reached."
        default: return "Fish Audio had a problem (\(code))."
        }
    }

    private func fail(_ why: String) {
        // Once it has begun to speak, starting over in another voice is worse.
        tell("failed", started ? ["why": why] : ["why": why, "text": text])
        stop()
    }

    private func play(all: Bool) {
        // Enough to start without running dry, then whatever has come.
        let need = all ? 2 : started ? rate / 5 : rate / 2
        guard held.count >= need else { return }
        let count = held.count / 2
        guard let b = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(count)), let out = b.floatChannelData?[0] else { return }
        held.withUnsafeBytes { raw in
            for i in 0..<count { out[i] = Float(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))) / 32768 }
        }
        b.frameLength = AVAudioFrameCount(count)
        held = Data(held.dropFirst(count * 2))
        if !started {
            do { try engine.start() } catch { return fail("No speaker is available.") }
            player.play()
            started = true
            tell("started")
        }
        waiting += 1
        let mine = turn
        player.scheduleBuffer(b, completionCallbackType: .dataPlayedBack) { _ in
            DispatchQueue.main.async {
                guard mine == self.turn else { return }
                self.waiting -= 1
                self.finish()
            }
        }
    }

    private func finish() {
        guard arrived, waiting == 0 else { return }
        tell("ended")
        stop()
    }

    func urlSession(_ s: URLSession, task: URLSessionTask, willPerformHTTPRedirection r: HTTPURLResponse, newRequest: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) { completionHandler(nil) }
    func urlSession(_ s: URLSession, dataTask: URLSessionDataTask, didReceive r: URLResponse, completionHandler: @escaping (URLSession.ResponseDisposition) -> Void) {
        if dataTask === task { status = (r as? HTTPURLResponse)?.statusCode ?? 0 }
        completionHandler(.allow)
    }
    func urlSession(_ s: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        guard dataTask === task else { return }
        guard status == 200 else { if problem.count < 4000 { problem.append(data) }; return }
        held.append(data)
        play(all: false)
    }
    func urlSession(_ s: URLSession, task t: URLSessionTask, didCompleteWithError error: Error?) {
        guard t === task else { return }
        guard status == 200, error == nil else { return fail(Talker.reason(status == 200 ? 0 : status, error, problem)) }
        arrived = true
        play(all: true)
        if waiting == 0 { started ? finish() : fail("Fish Audio sent no sound.") }
    }
}

let talker = Talker()
Thread.detachNewThread {
    while let line = readLine() {
        guard let m = (try? JSONSerialization.jsonObject(with: Data(line.utf8))) as? [String: Any] else { continue }
        DispatchQueue.main.async {
            if m["key"] != nil { talker.set(m) }
            else if let words = m["say"] as? String { talker.say(words) }
            else if m["warm"] != nil { talker.warm() }
            else if m["stop"] != nil { talker.stop() }
        }
    }
    exit(0) // The window closed.
}
RunLoop.main.run()
