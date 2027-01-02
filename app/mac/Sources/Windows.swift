import SwiftUI

/// First run, and whenever something Berkelium Dive needs has gone missing.
struct Setup: View {
    @ObservedObject var engine: Engine
    let done: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 68, height: 68).accessibilityHidden(true)
            Text("Set up Berkelium Dive").font(.system(size: 24, weight: .bold)).padding(.top, 10)
            Text(engine.online ? "Only what you send to an online model leaves this Mac." : engine.fishy ? "Everything but the spoken words stays on this Mac." : "Everything stays on this Mac.").foregroundStyle(.secondary).padding(.top, 4)
            VStack(spacing: 12) {
                row("cursorarrow.click.2", Setup.access, engine.reopen ? "Allowed. Berkelium Dive needs to reopen to use it." : "Lets Berkelium Dive read button names, click and type.", ok: engine.accessibility) {
                    if engine.reopen { Button("Reopen") { engine.relaunch() } } else { Button("Allow") { engine.requestAccess() } }
                }
                row("mic.fill", "Microphone and speech", "Optional. Your voice stays on this Mac.", ok: engine.hearing) { Button("Allow") { engine.requestHearing() } }
                row("cpu", "A model to think with", engine.thinks ? engine.modelName : "Get one with Ollama or LM Studio, then look again. Or use an online one, in Settings.", ok: engine.thinks) {
                    Button("Settings") { engine.openSettings() }.buttonStyle(.bordered)
                    Button("Look again") { engine.send("status") }
                }
            }.padding(.top, 24)
            Spacer(minLength: 20)
            HStack { Spacer(); Button("Done", action: done).buttonStyle(.borderedProminent).controlSize(.large).disabled(!engine.ready) }
        }
        .padding(24).frame(width: 520, height: 510)
    }

    /// macOS 27 gave this permission a new name.
    static var access: String { if #available(macOS 27, *) { return "Device Control and Data Access" }; return "Accessibility" }

    private func row<B: View>(_ symbol: String, _ title: String, _ note: String, ok: Bool, @ViewBuilder _ button: () -> B) -> some View {
        HStack(spacing: 14) {
            Image(systemName: symbol).font(.system(size: 17, weight: .medium)).foregroundStyle(.white).frame(width: 36, height: 36)
                .background(Color(hex: 0x1466ff), in: RoundedRectangle(cornerRadius: 9, style: .continuous)).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.system(size: 14, weight: .semibold))
                Text(note).font(.system(size: 12)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            if ok { Image(systemName: "checkmark.circle.fill").font(.system(size: 20)).foregroundStyle(.green).accessibilityLabel("Ready") }
            else { HStack { button() }.buttonStyle(.borderedProminent) }
        }
        .padding(14).background(.primary.opacity(0.05), in: RoundedRectangle(cornerRadius: 18, style: .continuous))
    }
}

struct Settings: View {
    @ObservedObject var engine: Engine
    @State private var deleted = false
    @State private var key = ""
    @State private var cloudKey = ""
    @State private var address = ""

    var body: some View {
        Form {
            Section {
                LabeledContent("Model") { Menu(engine.remote.map { "\($0.name), online" } ?? engine.modelName) { ModelList(engine: engine) }.fixedSize() }
                if engine.remote == nil, let best = engine.models.first, best.path != engine.model, !engine.model.isEmpty {
                    LabeledContent { Button("Switch") { engine.pick(path: best.path) } } label: { Text("\(best.name) works better here"); Text("Smaller models get unfamiliar tasks wrong far more often.") }
                }
                Picker("Size", selection: $engine.size) {
                    Text("Smaller").tag(0.85)
                    Text("Automatic").tag(1.0)
                    Text("Larger").tag(1.25)
                }
                LabeledContent("Open or talk", value: "⌃ ⌥ Space")
            } footer: { Text("Tap the shortcut to type. Hold it to talk.").foregroundStyle(.secondary) }
            Section { cloud }
            Section {
                Toggle(isOn: $engine.speaks) { Text("Say it when done"); Text(engine.fishy ? "Spoken by Fish Audio." : "Spoken on this Mac by \(engine.speaker.name).") }
                if engine.speaks { fish }
                Toggle(isOn: $engine.eyes) { Text("See apps that draw their own buttons"); Text(engine.eyes && !engine.eyesAllowed ? "Allow Screen Recording in System Settings, then reopen Berkelium Dive." : "Looks at the window it is working in, and moves the pointer there to click. \(engine.remote == nil ? "The picture stays in memory on this Mac." : "The picture is sent to your online model.") Needs a model that can see, such as Gemma 4 26B.") }
                Picker("Pointer speed", selection: $engine.pace) {
                    Text("Easy to follow").tag(300)
                    Text("Fast").tag(120)
                    Text("Fastest").tag(0)
                }
            }
            Section("Privacy") {
                LabeledContent { Button("Test", action: engine.verify) } label: { Text("Locked offline"); Text(lock) }
                LabeledContent {
                    Button("Show") { NSWorkspace.shared.open(FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Berkelium Dive")) }
                    Button(deleted ? "Deleted" : "Delete") { engine.send("clear_history"); deleted = true }.disabled(deleted)
                } label: { Text("History"); Text("Every action, kept only on this Mac.") }
            }
        }
        .formStyle(.grouped).frame(width: 480, height: 580)
    }
    @ViewBuilder private var cloud: some View {
        Toggle(isOn: $engine.online) { Text("Use online models"); Text("With your own API key. When you pick one, your request and what the window in front shows are sent to that company. It may charge you.") }
        if engine.online, !engine.cloudOnline {
            LabeledContent { Button("Reopen") { engine.relaunch() } } label: { Text("Reopen to start using them") }
        } else if engine.online {
            Picker("Company", selection: $engine.company) {
                ForEach(Company.allCases) { Text($0 == .other ? "Other (works like OpenAI’s)" : $0.name).tag($0) }
            }.onChange(of: engine.company) { _ in cloudKey = ""; address = "" }
            let c = engine.company, kept = engine.keyed.contains(c)
            if c == .other, !kept { TextField("Address", text: $address, prompt: Text(verbatim: "https://example.com/v1")) }
            LabeledContent {
                if kept { Button("Remove") { engine.saveKey(c, "") } } else {
                    SecureField("", text: $cloudKey, prompt: Text("Paste it here")).labelsHidden().textFieldStyle(.roundedBorder).frame(width: 120)
                    Button("Save") { engine.saveKey(c, cloudKey, address: address); cloudKey = "" }.disabled(cloudKey.isEmpty || (c == .other && !address.hasPrefix("https://")))
                }
            } label: { Text("API key"); Text(engine.cloudState[c].map { $0 == "Your key works." && engine.remote == nil ? "Your key works. Now pick a model above." : $0 } ?? (c.keys.isEmpty ? "Kept in your keychain." : "From \(c.keys). Kept in your keychain.")) }
        }
    }
    @ViewBuilder private var fish: some View {
        Toggle(isOn: $engine.fishy) { Text("Use Fish Audio’s voice"); Text("Sends what it says to Fish Audio. That can include words from your screen.") }
        if engine.fishy != engine.fishOnline {
            LabeledContent { Button("Reopen") { engine.relaunch() } } label: { Text("Reopen to \(engine.fishy ? "start" : "stop") using it") }
        } else if engine.fishy {
            LabeledContent {
                if engine.fishKeyed {
                    Button("Hear it") { engine.speak("Hi, this is how I sound now.") }
                    Button("Remove") { engine.saveFishKey("") }
                } else {
                    SecureField("", text: $key, prompt: Text("Paste it here")).labelsHidden().textFieldStyle(.roundedBorder).frame(width: 120)
                    Button("Save") { engine.saveFishKey(key); key = "" }.disabled(key.isEmpty)
                }
            } label: { Text("API key"); Text(engine.fishState.isEmpty ? "From fish.audio/app/api-keys. Kept in your keychain." : engine.fishState) }
            Picker("Quality", selection: $engine.fishModel) {
                Text("Free").tag("s3-pro-free")
                Text("Pro, paid by use").tag("s3-pro")
            }
            TextField("Voice ID", text: $engine.fishVoice, prompt: Text("Optional"))
        }
    }
    /// The helpers that may go online now.
    private var outside: String? {
        switch (engine.cloudOnline, engine.fishOnline) {
        case (true, true): return "online models and the Fish Audio voice"
        case (true, false): return "online models"
        case (false, true): return "the Fish Audio voice"
        default: return nil
        }
    }
    private var lock: String {
        switch engine.lock {
        case .locked: return outside.map { "Only \($0) can go online." } ?? "Berkelium Dive can’t reach the internet."
        case .checking: return "Trying to get online…"
        case .proven(let n): return "Tried \(n) ways to get online. All blocked." + (outside.map { " Separate from this: \($0)." } ?? "")
        case .open(let names): return "Not locked: \(names.joined(separator: ", "))"
        }
    }
}
