import SwiftUI

/// First run, and whenever something Berkelium Dive needs has gone missing.
struct Setup: View {
    @ObservedObject var engine: Engine
    let done: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 68, height: 68).accessibilityHidden(true)
            Text("Set up Berkelium Dive").font(.system(size: 24, weight: .bold)).padding(.top, 10)
            Text(engine.box.online ? "Only what you send to online models and tools leaves this Mac." : engine.online ? "Only what you send to an online model leaves this Mac." : engine.fishy ? "Everything but the spoken words stays on this Mac." : "Everything stays on this Mac.").foregroundStyle(.secondary).padding(.top, 4)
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
    enum Page: String, CaseIterable, Identifiable { case general = "General", voice = "Voice", tools = "Tools", privacy = "Privacy"; var id: String { rawValue } }
    @ObservedObject var engine: Engine
    @State var page = Page.general
    @State private var deleted = false
    @State private var key = ""
    @State private var cloudKey = ""
    @State private var address = ""

    var body: some View {
        VStack(spacing: 0) {
            Picker("Page", selection: $page) { ForEach(Page.allCases) { Text($0.rawValue).tag($0) } }
                .pickerStyle(.segmented).labelsHidden().padding(.horizontal, 20).padding(.top, 14).padding(.bottom, 2)
            Form {
                switch page {
                case .general: general
                case .voice: speech
                case .tools: Tools(engine: engine, box: engine.box)
                case .privacy: privacy
                }
            }.formStyle(.grouped)
        }
        .frame(width: 480, height: 580)
    }
    @ViewBuilder private var general: some View {
        Section {
            LabeledContent("Model") { Menu(engine.remote.map { "\($0.name), online" } ?? engine.modelName) { ModelList(engine: engine) }.fixedSize() }
            if engine.remote == nil, let best = engine.models.first, best.path != engine.model, !engine.model.isEmpty {
                LabeledContent { Button("Switch") { engine.pick(path: best.path) } } label: { Text("\(best.name) works better here"); Text("Smaller models get unfamiliar tasks wrong far more often.") }
            }
            cloud
        }
        Section {
            Toggle(isOn: $engine.eyes) { Text("See apps that draw their own buttons"); Text(engine.eyes && !engine.eyesAllowed ? "Allow Screen Recording in System Settings, then reopen Berkelium Dive." : "Looks at the window it is working in, and moves the pointer there to click. \(engine.remote == nil ? "The picture stays in memory on this Mac." : "The picture is sent to your online model.") Needs a model that can see, such as Gemma 4 26B.") }
            Picker("Pointer speed", selection: $engine.pace) {
                Text("Easy to follow").tag(300)
                Text("Fast").tag(120)
                Text("Fastest").tag(0)
            }
            Picker("Size", selection: $engine.size) {
                Text("Smaller").tag(0.85)
                Text("Automatic").tag(1.0)
                Text("Larger").tag(1.25)
            }
            LabeledContent("Open or talk", value: "⌃ ⌥ Space")
        } footer: { Text("Tap the shortcut to type. Hold it to talk.").foregroundStyle(.secondary) }
    }
    @ViewBuilder private var speech: some View {
        Section {
            Toggle(isOn: $engine.speaks) { Text("Say it when done"); Text("Reads out the result.") }
            if engine.speaks { voice }
        }
    }
    @ViewBuilder private var privacy: some View {
        Section {
            LabeledContent { Button("Test", action: engine.verify) } label: { Text("Locked offline"); Text(lock) }
            LabeledContent {
                Button("Show") { NSWorkspace.shared.open(FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Berkelium Dive")) }
                Button(deleted ? "Deleted" : "Delete") { engine.send("clear_history"); deleted = true }.disabled(deleted)
            } label: { Text("History"); Text("Every action, kept only on this Mac.") }
        }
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
    @ViewBuilder private var voice: some View {
        Picker(selection: $engine.talk) {
            Text("Kokoro, on this Mac").tag(Talk.kokoro)
            Text("\(engine.speaker.name), your Mac’s own").tag(Talk.mac)
            Text("Fish Audio, online").tag(Talk.fish)
        } label: {
            Text("Voice")
            switch engine.talk {
            case .kokoro: Text(!engine.kokoroState.isEmpty ? engine.kokoroState : Kokoro.here ? "Nothing it says leaves this Mac." : "Not installed yet, so your Mac’s voice speaks. The README says how.")
            case .mac: Text("Nothing it says leaves this Mac.")
            case .fish: Text("Sends what it says to Fish Audio. That can include words from your screen.")
            }
        }
        if engine.talk == .kokoro, Kokoro.here {
            LabeledContent("Speaker") {
                Picker("", selection: $engine.kokoroVoice) { ForEach(Kokoro.voices, id: \.self) { Text(Kokoro.name($0)).tag($0) } }.labelsHidden().fixedSize()
                Button("Hear it") { engine.speak("Hi, this is how I sound now.") }
            }
        }
        if engine.talk == .fish { fish }
    }
    @ViewBuilder private var fish: some View {
        if !engine.fishOnline {
            LabeledContent { Button("Reopen") { engine.relaunch() } } label: { Text("Reopen to start using it"); Text("Until then, your Mac’s voice speaks.") }
        } else {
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
        let all = [engine.cloudOnline ? "online models" : nil, engine.fishOnline ? "the Fish Audio voice" : nil, engine.box.online ? "web search and connectors" : nil].compactMap { $0 }
        return all.isEmpty ? nil : ListFormatter.localizedString(byJoining: all)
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

/// Web search, connectors and skills.
struct Tools: View {
    @ObservedObject var engine: Engine
    @ObservedObject var box: Toolbox
    enum Kind { case online, program }
    @State var adding: Kind?
    @State private var name = ""
    @State private var place = ""
    @State private var secrets = ""
    @State private var problem = ""

    var body: some View {
        Section {
            if box.needsReopening { LabeledContent { Button("Reopen") { engine.relaunch() } } label: { Text("Reopen to start using what you added") } }
            Toggle(isOn: $box.web) { Text("Web search"); Text(box.web ? box.state["web"].map { $0.hasPrefix("Ready") ? "Ready. Searches are sent to Exa." : $0 } ?? "Searches are sent to Exa." : "Looks things up while it works. Searches are sent to Exa, free up to a limit.") }
        }
        Section {
            ForEach(box.all) { c in
                VStack(alignment: .leading, spacing: 6) {
                    Toggle(isOn: Binding(get: { c.on }, set: { box.turn(c, on: $0) })) { Text(c.name); Text(c.on ? box.state[c.id] ?? (c.isProgram ? c.command : c.url) : "Off").lineLimit(2) }
                    if c.on {
                        HStack {
                            Toggle("Read without asking", isOn: Binding(get: { c.trusted }, set: { box.trust(c, $0) })).toggleStyle(.checkbox).font(.callout).help("Only for tools that say they change nothing. Turn it on if you trust who made this.")
                            Spacer()
                            Button("Remove") { box.remove(c) }.controlSize(.small)
                        }
                    }
                }
            }
            if let adding { form(adding) } else {
                HStack {
                    Button("Add online connector…") { begin(.online) }
                    Button("Add program…") { begin(.program) }
                }
            }
        } header: { Text("Connectors") } footer: { Text("They work with the MCP standard. You are asked each time, and see what will be sent. Tick “Read without asking” for one you trust to only look things up.").foregroundStyle(.secondary) }
        Section {
            Toggle(isOn: $engine.skilled) { Text("Use skills"); Text(engine.skills.isEmpty ? "None yet. A skill is a folder with a SKILL.md that says how you like something done." : engine.skills.joined(separator: ", ")) }
            LabeledContent("Skills folder") {
                Button("Show") {
                    try? FileManager.default.createDirectory(at: Engine.skillFolder, withIntermediateDirectories: true)
                    NSWorkspace.shared.open(Engine.skillFolder)
                }
                Button("Look again") { engine.send("status") }
            }
        } header: { Text("Skills") }
    }
    private func begin(_ kind: Kind) { adding = kind; name = ""; place = ""; secrets = ""; problem = "" }
    @ViewBuilder private func form(_ kind: Kind) -> some View {
        TextField("Name", text: $name, prompt: Text("My notes"))
        if kind == .online {
            TextField("Address", text: $place, prompt: Text(verbatim: "https://example.com/mcp"))
            SecureField("Key", text: $secrets, prompt: Text("If it needs one"))
        } else {
            TextField("Command", text: $place, prompt: Text(verbatim: "npx -y some-mcp-server"), axis: .vertical).font(.system(.body, design: .monospaced))
            SecureField("Setting", text: $secrets, prompt: Text(verbatim: "If it needs one: API_KEY=…"))
            Label("This runs a program on your Mac each time Berkelium Dive opens. It can read your files and go online. Add it only if you trust who made it.", systemImage: "exclamationmark.triangle").font(.callout).foregroundStyle(.orange)
        }
        if !problem.isEmpty { Text(problem).font(.callout).foregroundStyle(.red) }
        HStack {
            Spacer()
            Button("Cancel") { adding = nil }
            Button(kind == .program ? "Add and run" : "Add") {
                let at = place.trimmingCharacters(in: .whitespacesAndNewlines), called = name.trimmingCharacters(in: .whitespacesAndNewlines)
                let c = kind == .online ? Connector(name: called, url: at) : Connector(name: called, command: at)
                if box.add(c, secrets: secrets.trimmingCharacters(in: .whitespacesAndNewlines)) { adding = nil; secrets = "" } else { problem = "The key couldn’t be saved in your keychain." }
            }
            .buttonStyle(.borderedProminent)
            .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty || (kind == .online ? !place.trimmingCharacters(in: .whitespaces).hasPrefix("https://") : place.trimmingCharacters(in: .whitespaces).isEmpty))
        }
    }
}
