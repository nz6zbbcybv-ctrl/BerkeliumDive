import AVFoundation
import Combine
import ApplicationServices
import Foundation
import Speech
import SwiftUI

/// Everything the window shows, and the pipe to the process that does the work.
@MainActor
final class Engine: ObservableObject {
    struct Step: Identifiable { let id: Int; let note: String; var failed = false }
    struct Model: Decodable, Identifiable, Hashable { let name: String; let path: String; let gigabytes: Double; var id: String { path } }
    struct Question: Equatable { enum Kind: String { case approve, plan, detail, resume }; let kind: Kind; let text: String }
    enum Mode { case idle, listening, working }
    /// How much it may do by itself. The worker keeps to it, not this window.
    enum Access: String, CaseIterable, Identifiable {
        case chat, plan, auto, full
        var id: String { rawValue }
        var name: String { ["chat": "Chat", "plan": "Plan", "auto": "Auto", "full": "Full access"][rawValue]! }
        var note: String {
            switch self {
            case .chat: return "Only talks. Touches nothing."
            case .plan: return "Shows the steps and waits for your yes."
            case .auto: return "Gets on with it. Asks about anything unusual."
            case .full: return "Asks only about what can’t be undone."
            }
        }
        var symbol: String { ["chat": "bubble.left", "plan": "list.bullet", "auto": "bolt", "full": "bolt.shield"][rawValue]! }
    }
    enum Lock { case locked, checking, proven(Int), open([String]) }

    @Published var mode = Mode.idle
    @Published var goal = ""
    @Published var access = Access(rawValue: UserDefaults.standard.string(forKey: "access") ?? "") ?? .auto { didSet { UserDefaults.standard.set(access.rawValue, forKey: "access") } }
    @Published var steps: [Step] = []
    @Published var message = ""
    @Published var question: Question?
    @Published var stopping = false
    /// The model is being loaded.
    @Published var waking = false
    @Published var lock = Lock.locked
    @Published var level: Float = 0
    /// The orb is out, rather than the typing field.
    @Published var talking = false
    /// 1 is right for the screen. The person can nudge it.
    @Published var size = UserDefaults.standard.object(forKey: "size") as? Double ?? 1 { didSet { UserDefaults.standard.set(size, forKey: "size"); resized() } }
    @Published var scale: CGFloat = 1
    /// Says the result out loud.
    @Published var speaks = UserDefaults.standard.object(forKey: "speaks") as? Bool ?? true { didSet { UserDefaults.standard.set(speaks, forKey: "speaks"); if !speaks { hush() } } }
    /// How long the pointer is shown before each action, in milliseconds.
    @Published var pace = UserDefaults.standard.object(forKey: "pace") as? Int ?? 120 { didSet { UserDefaults.standard.set(pace, forKey: "pace"); sendPace() } }
    /// Read apps that name nothing from a picture of their window. Off at first.
    @Published var eyes = UserDefaults.standard.bool(forKey: "eyes") { didSet { UserDefaults.standard.set(eyes, forKey: "eyes"); send("eyes", ["on": eyes, "ask": true]) } }
    @Published var eyesAllowed = false
    /// The voice results are said with. Fish Audio sends the spoken words to its servers.
    @Published var talk = Talk(rawValue: UserDefaults.standard.string(forKey: "talk") ?? "") ?? .kokoro { didSet {
        UserDefaults.standard.set(talk.rawValue, forKey: "talk")
        hush()
        if talk != .kokoro { kokoro.quit() }
        // Leaving it needs no reopening: the helper ends at once.
        if talk != .fish { fish.quit(); fishOnline = false }
    } }
    @Published var kokoroVoice = UserDefaults.standard.string(forKey: "kokoroVoice") ?? "af_heart" { didSet { UserDefaults.standard.set(kokoroVoice, forKey: "kokoroVoice") } }
    @Published var kokoroState = ""
    private let kokoro = Kokoro()
    var fishy: Bool { talk == .fish }
    @Published var fishModel = UserDefaults.standard.string(forKey: "fishModel") ?? "s3-pro-free" { didSet { UserDefaults.standard.set(fishModel, forKey: "fishModel"); tellFish() } }
    @Published var fishVoice = UserDefaults.standard.string(forKey: "fishVoice") ?? "" { didSet { UserDefaults.standard.set(fishVoice, forKey: "fishVoice"); tellFish() } }
    @Published var fishState = ""
    @Published var fishKeyed = false
    @Published var fishOnline = false
    private var fishKey = ""
    private let fish = Helper()
    /// Think with a company's model, which sends it the request and the screen. Off at first.
    @Published var online = UserDefaults.standard.bool(forKey: "online") { didSet {
        UserDefaults.standard.set(online, forKey: "online")
        // Turning it off needs no reopening: the helper ends at once.
        if !online { cloud.quit(); cloudOnline = false; remotes = [:]; tellOnline() }
    } }
    @Published var cloudOnline = false
    @Published var company = Company(rawValue: UserDefaults.standard.string(forKey: "company") ?? "") ?? .openai { didSet { UserDefaults.standard.set(company.rawValue, forKey: "company") } }
    @Published var keyed: Set<Company> = []
    @Published var remotes: [Company: [Remote]] = [:]
    @Published var cloudState: [Company: String] = [:]
    /// The online model that was picked. Kept while online models are off.
    @Published var picked = UserDefaults.standard.data(forKey: "picked").flatMap { try? JSONDecoder().decode(Remote.self, from: $0) }
    private let cloud = Helper()
    let box = Toolbox()
    private var boxing: AnyCancellable?
    /// Directions the person installed, by name.
    @Published var skills: [String] = []
    @Published var skilled = UserDefaults.standard.object(forKey: "skilled") as? Bool ?? true { didSet { UserDefaults.standard.set(skilled, forKey: "skilled"); send("skills", ["on": skilled]) } }
    static let skillFolder = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Berkelium Dive/skills")
    @Published var side = HorizontalAlignment.center

    @Published var known = false
    @Published var accessibility = true
    @Published var models: [Model] = []
    @Published var model = ""
    @Published var idleMinutes = 3
    @Published var hearing = Voice.ready
    /// Allowed, but this copy started before that and can't use it yet.
    @Published var reopen = false

    /// Asks the window to come forward, without taking over the keyboard.
    var reveal: () -> Void = {}
    var hide: () -> Void = {}, resized: () -> Void = {}, openSettings: () -> Void = {}, openSetup: () -> Void = {}
    /// Shows where the next action lands. nil when the task is over.
    var point: (CGRect?) -> Void = { _ in }
    /// A key or click already on its way must not approve anything.
    private var armedAt = Date.distantPast
    private var watching: Timer?
    private var refused = 0
    private var process: Process?
    private var input: FileHandle?
    private var pending = Data()
    private let voice = Voice()
    let speaker = Speaker()
    private var hinting: Timer?

    func launch(helper: URL) throws {
        let p = Process(), i = Pipe(), o = Pipe()
        p.executableURL = helper
        p.arguments = ["serve"]
        p.standardInput = i
        p.standardOutput = o
        p.standardError = FileHandle.nullDevice
        o.fileHandleForReading.readabilityHandler = { h in
            let data = h.availableData
            if data.isEmpty { h.readabilityHandler = nil }
            DispatchQueue.main.async { MainActor.assumeIsolated { self.receive(data) } }
        }
        p.terminationHandler = { _ in
            DispatchQueue.main.async { MainActor.assumeIsolated { self.finish("The part that does the work stopped. Please reopen Berkelium Dive.") } }
        }
        try p.run()
        process = p
        input = i.fileHandleForWriting
        sendPace()
        send("eyes", ["on": eyes])
        send("skills", ["on": skilled])
        box.send = { [weak self] in self?.send($0, $1) }
        boxing = box.objectWillChange.sink { [weak self] in self?.objectWillChange.send() }
    }
    /// Only called before this app locks itself offline, and only if it was turned on.
    func launchFish(helper: URL) {
        guard fishy else { return }
        fishKey = Secret.fish.read() ?? ""
        fishKeyed = !fishKey.isEmpty
        fish.heard = { e in
            let why = e["why"] as? String ?? "", text = e["text"] as? String
            switch e["event"] as? String {
            case "valid": self.fishState = "Your key works."
            case "started": self.fishState = "Working."
            case "failed":
                self.fishState = why
                // Never silent: the Mac's own voice takes over.
                if let text, self.speaks { self.speaker.say(text) }
            default: break
            }
        }
        fish.launch(helper)
        fishOnline = fish.running
        tellFish()
    }
    private func tellFish() { if !fishKey.isEmpty { fish.send(["key": fishKey, "model": fishModel, "voice": fishVoice.trimmingCharacters(in: .whitespacesAndNewlines)]) } }
    func saveFishKey(_ key: String) {
        let key = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard Secret.fish.save(key) else { fishState = "The key couldn’t be saved in your keychain."; return }
        fishKey = key
        fishKeyed = !key.isEmpty
        fishState = ""
        tellFish()
        if fishKeyed { fish.send(["warm": true]) }
    }
    private var useFish: Bool { fishy && fishKeyed && fish.running }
    /// Kokoro's voice reads letters it knows. Other writing is left to the Mac's.
    private func useKokoro(_ text: String) -> Bool {
        let letters = text.unicodeScalars.filter(\.properties.isAlphabetic)
        return talk == .kokoro && Kokoro.here && letters.filter { $0.value < 0x250 }.count * 2 >= letters.count
    }
    private var kokoroName: String { let all = Kokoro.voices; return all.contains(kokoroVoice) ? kokoroVoice : all.first ?? kokoroVoice }
    func speak(_ text: String) {
        if useFish { fish.send(["say": Speaker.short(text)]) } else if useKokoro(text) {
            kokoro.failed = { text, why in
                self.kokoroState = why
                if self.speaks { self.speaker.say(text) }
            }
            kokoroState = ""
            kokoro.say(Speaker.short(text), kokoroName)
        } else { speaker.say(text) }
    }
    /// Gets the voice ready while the work is being done.
    private func warmVoice() {
        if useFish { fish.send(["warm": true]) } else if useKokoro("") { kokoro.warm(kokoroName) } else { speaker.warm() }
    }
    func hush() {
        speaker.stop()
        kokoro.stop()
        fish.send(["stop": true])
    }

    // MARK: Online models

    /// Only called before this app locks itself offline, and only if it was turned on.
    func launchCloud(helper: URL) {
        guard online else { return }
        cloud.heard = { e in
            let company = Company(rawValue: e["provider"] as? String ?? "") ?? .other
            switch e["event"] as? String {
            case "models":
                self.remotes[company] = (e["models"] as? [[String: Any]] ?? []).compactMap { m in
                    guard let id = m["id"] as? String else { return nil }
                    return Remote(company: company.rawValue, model: id, name: m["name"] as? String ?? id, sees: m["sees"] as? Bool ?? false)
                }
                self.cloudState[company] = "Your key works."
            case "no_models":
                self.remotes[company] = nil
                self.cloudState[company] = e["why"] as? String ?? ""
            case "thought":
                var answer = e
                answer["event"] = nil
                self.send("thought", answer)
            default: break
            }
        }
        cloud.launch(helper)
        cloudOnline = cloud.running
        for company in Company.allCases {
            if let kept = Secret.online(company.rawValue).read(), !kept.isEmpty { tellCloud(company, kept) }
        }
        tellOnline()
    }
    /// The address of another service is kept together with its key, so the key
    /// can't end up at a different address.
    private func tellCloud(_ company: Company, _ kept: String) {
        let parts = kept.split(separator: "\n", maxSplits: 1).map(String.init)
        cloud.send(["set": company.rawValue, "key": parts.first ?? "", "address": parts.count > 1 ? parts[1] : ""])
        if kept.isEmpty { keyed.remove(company); return }
        keyed.insert(company)
        cloudState[company] = "Checking the key…"
        cloud.send(["list": company.rawValue])
    }
    func saveKey(_ company: Company, _ key: String, address: String = "") {
        let key = key.components(separatedBy: .whitespacesAndNewlines).joined(), address = address.trimmingCharacters(in: .whitespacesAndNewlines)
        let kept = key.isEmpty ? "" : company == .other ? key + "\n" + address : key
        guard Secret.online(company.rawValue).save(kept) else { cloudState[company] = "The key couldn’t be saved in your keychain."; return }
        cloudState[company] = nil
        remotes[company] = nil
        tellCloud(company, kept)
        tellOnline()
    }
    /// The online model in use now, if any.
    var remote: Remote? {
        guard online, cloudOnline, let picked, let company = Company(rawValue: picked.company), keyed.contains(company) else { return nil }
        return picked
    }
    private func tellOnline() {
        send("online", remote.map { ["provider": $0.company, "model": $0.model, "sees": $0.sees] } ?? [:])
    }
    func pick(_ remote: Remote?) {
        picked = remote
        UserDefaults.standard.set(remote.flatMap { try? JSONEncoder().encode($0) }, forKey: "picked")
        tellOnline()
    }
    /// A model on this Mac, which also means no online one.
    func pick(path: String) {
        pick(nil)
        guard path != model else { return }
        model = path
        send("choose_model", ["path": path])
    }

    private func sendPace() { send("pace", ["millis": pace]) }

    func send(_ command: String, _ extra: [String: Any] = [:]) {
        var message = extra
        message["cmd"] = command
        guard var data = try? JSONSerialization.data(withJSONObject: message) else { return }
        data.append(10)
        try? input?.write(contentsOf: data)
    }

    // MARK: From the worker

    private func receive(_ data: Data) {
        pending.append(data)
        while let end = pending.firstIndex(of: 10) {
            let line = pending[pending.startIndex..<end]
            pending = Data(pending[pending.index(after: end)...])
            if let event = (try? JSONSerialization.jsonObject(with: line)) as? [String: Any] { handle(event) }
        }
    }

    func handle(_ e: [String: Any]) {
        switch e["event"] as? String {
        case "waking": waking = true
        case "think":
            if remote != nil, cloud.running { cloud.send(["think": e]) } else { send("thought", ["id": e["id"] ?? 0, "error": "Online models aren’t running. Reopen Berkelium Dive, or pick a model on this Mac."]) }
        case "think_stop": cloud.send(["stop": true])
        case "tool": box.use(e)
        case "tool_stop": box.stop()
        case "step":
            waking = false
            steps.append(Step(id: (steps.last?.id ?? 0) + 1, note: e["note"] as? String ?? ""))
            if steps.count > 5 { steps.removeFirst() }
        case "point":
            if let at = e["at"] as? [Double], at.count == 4 { point(CGRect(x: at[0], y: at[1], width: at[2], height: at[3])) }
        case "step_done":
            if e["ok"] as? Bool == false, !steps.isEmpty { steps[steps.count - 1].failed = true }
        case "question":
            guard let kind = Question.Kind(rawValue: e["kind"] as? String ?? "") else { return }
            armedAt = Date().addingTimeInterval(0.5)
            question = Question(kind: kind, text: (e["steps"] as? [String])?.enumerated().map { "\($0 + 1). \($1)" }.joined(separator: "\n") ?? (e["why"] ?? e["question"]) as? String ?? "")
            reveal()
        case "finished":
            let stopped = e["outcome"] as? String == "stopped", text = (e["message"] ?? e["why"]) as? String ?? ""
            finish(stopped ? "Stopped." : text)
            if !stopped, speaks { speak(text) }
        case "problem":
            message = e["why"] as? String ?? ""
        case "verified":
            let open = e["open"] as? [String] ?? []
            lock = open.isEmpty ? .proven(e["tried"] as? Int ?? 0) : .open(open)
            if open.isEmpty {
                DispatchQueue.main.asyncAfter(deadline: .now() + 6) { if case .proven = self.lock { self.lock = .locked } }
            }
        case "status":
            let first = !known
            known = true
            accessibility = e["accessibility"] as? Bool ?? false
            eyesAllowed = e["eyes"] as? Bool ?? false
            if accessibility { refused = 0; reopen = false } else if AXIsProcessTrusted() { refused += 1; reopen = refused > 2 } else { refused = 0 }
            watchForAccess()
            idleMinutes = e["idle_minutes"] as? Int ?? 3
            skills = e["skills"] as? [String] ?? []
            model = e["model"] as? String ?? ""
            if let list = e["models"], let data = try? JSONSerialization.data(withJSONObject: list) {
                models = (try? JSONDecoder().decode([Model].self, from: data)) ?? []
            }
            if first, !ready, !CommandLine.arguments.contains("--background") { openSetup() }
        default: break
        }
    }

    /// Notices by itself when the person flips the switch. Asking macOS costs
    /// nothing, so the worker is only woken once the answer is yes.
    private func watchForAccess() {
        guard !accessibility, !reopen else { watching?.invalidate(); watching = nil; return }
        guard watching == nil else { return }
        watching = .scheduledTimer(withTimeInterval: 1.5, repeats: true) { _ in
            MainActor.assumeIsolated { if AXIsProcessTrusted() { self.send("status") } }
        }
        watching?.tolerance = 0.5
    }

    private func finish(_ text: String) {
        mode = .idle
        talking = false
        waking = false
        point(nil)
        stopping = false
        question = nil
        message = text
        goal = ""
        reveal()
    }

    // MARK: From the person

    var thinks: Bool { !models.isEmpty || remote != nil }
    var ready: Bool { accessibility && thinks }
    var modelName: String { if let remote { return remote.name }; return models.first { $0.path == model }?.name ?? "Choose one in Settings" }

    /// The line that says what is happening right now.
    var now: String? {
        guard mode == .working else { return nil }
        if stopping { return "Stopping" }
        guard let s = steps.last else { return waking ? "Waking up" : access == .plan ? "Planning" : "Thinking" }
        return s.failed ? "Trying another way" : s.note
    }

    /// Loading the model starts when the person begins to ask.
    func warm() {
        guard mode == .idle, ready else { return }
        send("warm")
        if speaks, useKokoro("") { kokoro.warm(kokoroName) }
    }

    /// Passes on what has been typed or said at each short pause, so the first
    /// step is often worked out by the time the request is finished. Nothing is
    /// done about it until then.
    func hint() {
        hinting?.invalidate()
        let text = goal.trimmingCharacters(in: .whitespacesAndNewlines)
        // An online model is asked nothing before the request is sent.
        guard mode != .working, ready, remote == nil, text.count > 5, access == .auto || access == .full else { return }
        hinting = .scheduledTimer(withTimeInterval: 0.22, repeats: false) { _ in
            MainActor.assumeIsolated { if self.mode != .working { self.send("hint", ["goal": text]) } }
        }
    }

    /// Puts the last answer away, and stops reading it out.
    func dismiss() {
        hush()
        message = ""
    }

    func start() {
        let text = goal.trimmingCharacters(in: .whitespacesAndNewlines)
        guard mode != .working, !text.isEmpty else { return }
        // Say what is missing instead of doing nothing. The words are kept.
        guard ready else { talking = false; return openSetup() }
        hinting?.invalidate()
        goal = text
        steps = []
        dismiss()
        mode = .working
        send("start", ["goal": text, "mode": access.rawValue])
        if speaks { warmVoice() }
    }

    func answer(_ yes: Bool, text: String? = nil) {
        guard question != nil, !yes || Date() >= armedAt else { return }
        question = nil
        send("answer", text.map { ["yes": yes, "text": $0] } ?? ["yes": yes])
    }

    func stop() {
        stopping = true
        question = nil
        send("stop")
    }

    func verify() {
        if case .checking = lock { return }
        lock = .checking
        send("verify")
    }

    /// After an update macOS can keep showing the switch as on while ignoring
    /// it, because it belongs to the old copy. Berkelium Dive drops its own dead entry,
    /// so the switch that appears next is one that works. macOS refuses this
    /// from inside the network lock, so it has to happen before locking.
    static func dropDeadPermission() {
        guard !AXIsProcessTrusted(), let me = Bundle.main.bundleIdentifier else { return }
        let reset = Process()
        reset.executableURL = URL(fileURLWithPath: "/usr/bin/tccutil")
        reset.arguments = ["reset", "Accessibility", me]
        reset.standardOutput = FileHandle.nullDevice
        reset.standardError = FileHandle.nullDevice
        if (try? reset.run()) != nil { reset.waitUntilExit() }
    }

    func requestAccess() { _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary) }

    func requestHearing() {
        if Voice.refused, let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone") { NSWorkspace.shared.open(url) }
        Voice.request { self.hearing = Voice.ready }
    }

    func relaunch() {
        let open = Process()
        open.executableURL = URL(fileURLWithPath: "/bin/sh")
        open.arguments = ["-c", "sleep 1; exec /usr/bin/open \"$0\"", Bundle.main.bundlePath]
        try? open.run()
        NSApp.terminate(nil)
    }

    /// Command-D, like the microphone button, swaps between talking and typing.
    func swap() {
        if mode == .listening { cancelListening() } else { beginListening() }
    }

    func beginListening() {
        guard mode == .idle else { return }
        guard ready else { return openSetup() }
        hush()
        send("warm")
        guard Voice.ready else {
            if Voice.refused { message = "I can’t hear you yet. Allow Microphone and Speech Recognition for Berkelium Dive in System Settings, under Privacy & Security." } else { requestHearing() }
            return
        }
            do {
                try self.voice.start { heard in
                    switch heard {
                    case .level(let v): self.level = v
                    case .words(let text, let last):
                        guard self.mode == .listening else { return }
                        self.goal = text
                        if last { self.mode = .idle; self.start() } else { self.hint() }
                    case .nothing:
                        if self.mode == .listening { self.mode = .idle; self.talking = false }
                    }
                }
                self.goal = ""
                self.message = ""
                self.steps = []
                self.talking = true
                self.mode = .listening
            } catch {
                self.message = error.localizedDescription
            }
    }

    func cancelListening() {
        voice.cancel()
        mode = .idle
        talking = false
        level = 0
        goal = ""
    }

    func endListening() {
        guard mode == .listening else { return }
        level = 0
        voice.finish()
        // The last word usually lands at once. Don't wait long for it.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.7) {
            guard self.mode == .listening, !self.goal.isEmpty, !self.voice.listening else { return }
            self.voice.cancel()
            self.mode = .idle
            self.start()
        }
    }
}

/// Speech to text on this Mac only. If a language isn't available on the
/// device, this fails rather than using Apple's servers.
@MainActor
final class Voice {
    enum Heard { case words(String, last: Bool), level(Float), nothing }
    struct Problem: LocalizedError { let errorDescription: String? }

    private var engine: AVAudioEngine?
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?

    static var ready: Bool { SFSpeechRecognizer.authorizationStatus() == .authorized && AVCaptureDevice.authorizationStatus(for: .audio) == .authorized }
    static var refused: Bool { [.denied, .restricted].contains(SFSpeechRecognizer.authorizationStatus()) || [.denied, .restricted].contains(AVCaptureDevice.authorizationStatus(for: .audio)) }

    /// macOS asks for the two one after the other.
    nonisolated static func request(_ then: @escaping @MainActor () -> Void) {
        SFSpeechRecognizer.requestAuthorization { _ in
            AVCaptureDevice.requestAccess(for: .audio) { _ in DispatchQueue.main.async { MainActor.assumeIsolated { then() } } }
        }
    }

    func start(_ heard: @escaping @MainActor (Heard) -> Void) throws {
        task?.cancel()
        guard let recognizer = SFSpeechRecognizer(), recognizer.supportsOnDeviceRecognition else {
            throw Problem(errorDescription: "On-device speech isn’t available for your Mac’s language, so I can’t listen without sending audio away.")
        }
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
        let engine = AVAudioEngine()
        let format = engine.inputNode.outputFormat(forBus: 0)
        guard format.sampleRate > 0 else { throw Problem(errorDescription: "No microphone is available.") }
        Voice.tap(engine.inputNode, format, request) { v in DispatchQueue.main.async { MainActor.assumeIsolated { heard(.level(v)) } } }
        try engine.start()
        self.engine = engine
        self.request = request
        task = recognizer.recognitionTask(with: request) { result, error in
            let text = result?.bestTranscription.formattedString, last = result?.isFinal ?? false, failed = error != nil
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    if let text, !text.isEmpty { heard(.words(text, last: last)) } else if failed || last { heard(.nothing) }
                }
            }
        }
    }

    /// Runs on the audio thread.
    private nonisolated static func tap(_ node: AVAudioInputNode, _ format: AVAudioFormat, _ request: SFSpeechAudioBufferRecognitionRequest, _ level: @escaping @Sendable (Float) -> Void) {
        node.installTap(onBus: 0, bufferSize: 2048, format: format) { buffer, _ in
            request.append(buffer)
            guard let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return }
            let sum = (0..<Int(buffer.frameLength)).reduce(Float(0)) { $0 + samples[$1] * samples[$1] }
            level(min(1, (sum / Float(buffer.frameLength)).squareRoot() * 9))
        }
    }

    var listening: Bool { engine != nil }

    func cancel() {
        task?.cancel()
        task = nil
        finish()
    }

    /// Turns the microphone off. The last words arrive shortly after.
    func finish() {
        engine?.stop()
        engine?.inputNode.removeTap(onBus: 0)
        engine = nil
        request?.endAudio()
        request = nil
    }
}

/// Reads results out loud with a voice that lives on this Mac. It works inside
/// the network lock, so what it says goes nowhere.
@MainActor
final class Speaker {
    private lazy var speech = AVSpeechSynthesizer()
    private lazy var voice = Speaker.best()

    /// The best voice installed for this language. Better ones can be added in
    /// System Settings, and are used from the next start.
    static func best() -> AVSpeechSynthesisVoice? {
        let code = AVSpeechSynthesisVoice.currentLanguageCode()
        let better = AVSpeechSynthesisVoice.speechVoices().filter { $0.language == code && $0.quality != .default }
        return better.max { $0.quality.rawValue < $1.quality.rawValue } ?? AVSpeechSynthesisVoice(language: code)
    }
    var name: String { voice?.name ?? "None" }

    private func line(_ text: String) -> AVSpeechUtterance {
        let u = AVSpeechUtterance(string: text)
        u.voice = voice
        u.rate = AVSpeechUtteranceDefaultSpeechRate * 1.06
        return u
    }
    /// The first words are slow to start, so say some to nobody beforehand.
    func warm() { if !speech.isSpeaking { speech.write(line("Done")) { _ in } } }
    func say(_ text: String) {
        stop()
        let short = Speaker.short(text)
        if !short.isEmpty { speech.speak(line(short)) }
    }
    func stop() { speech.stopSpeaking(at: .immediate) }

    /// Long answers are for reading. Only their start is spoken.
    nonisolated static func short(_ text: String, most: Int = 200) -> String {
        guard text.count > most else { return text }
        var out = ""
        text.enumerateSubstrings(in: text.startIndex..., options: .bySentences) { s, _, _, stop in
            guard let s, out.isEmpty || out.count + s.count <= most else { stop = true; return }
            out += s
        }
        return out.count > most * 2 ? String(out.prefix(most)) : out.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}
