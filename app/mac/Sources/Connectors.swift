import Foundation

/// A tool server the person added: an address online, or a program on this Mac.
struct Connector: Codable, Identifiable, Equatable {
    let id: String, name: String, url: String, command: String
    var on: Bool
    /// Tools that say they only read may be used without asking.
    var trusted = false
    init(id: String = UUID().uuidString, name: String, url: String = "", command: String = "", on: Bool = true) {
        (self.id, self.name, self.url, self.command, self.on) = (id, name, url, command, on)
    }
    var isProgram: Bool { url.isEmpty }

    /// Exa answers searches without a key, up to a limit it sets.
    static let web = Connector(id: "web", name: "Web search", url: "https://mcp.exa.ai/mcp?tools=web_search_exa,web_fetch_exa")

    /// Splits a command the way a terminal would, but runs no shell.
    static func words(_ line: String) -> [String] {
        var out: [String] = [], word = "", open: Character?, any = false, escaped = false
        for c in line {
            if escaped { word.append(c); escaped = false }
            else if c == "\\", open != "'" { escaped = true; any = true }
            else if let q = open { if c == q { open = nil } else { word.append(c) } }
            else if c == "'" || c == "\"" { open = c; any = true }
            else if c.isWhitespace { if any || !word.isEmpty { out.append(word) }; word = ""; any = false }
            else { word.append(c) }
        }
        if any || !word.isEmpty { out.append(word) }
        return out
    }
    /// "Name: value" or "NAME=value", one on each line. A key alone is a bearer token.
    static func secrets(_ text: String, program: Bool) -> [String: String] {
        var out: [String: String] = [:]
        for line in text.components(separatedBy: .newlines).map({ $0.trimmingCharacters(in: .whitespaces) }) where !line.isEmpty {
            if let cut = line.firstIndex(of: program ? "=" : ":") {
                out[line[..<cut].trimmingCharacters(in: .whitespaces)] = line[line.index(after: cut)...].trimmingCharacters(in: .whitespaces)
            } else if !program { out["Authorization"] = line.hasPrefix("Bearer ") ? line : "Bearer " + line }
        }
        return out
    }
}

extension Secret {
    static func connector(_ id: String) -> Secret { Secret(service: "Berkelium Dive Connectors", account: id) }
}

/// Web search and connectors, and the helper that reaches them.
@MainActor
final class Toolbox: ObservableObject {
    struct Tool { let name: String, about: String, schema: [String: Any], reads: Bool }

    @Published var web = UserDefaults.standard.bool(forKey: "web") { didSet { UserDefaults.standard.set(web, forKey: "web"); web ? connect(.web) : drop("web") } }
    @Published var all: [Connector] = UserDefaults.standard.data(forKey: "connectors").flatMap { try? JSONDecoder().decode([Connector].self, from: $0) } ?? [] { didSet { UserDefaults.standard.set(try? JSONEncoder().encode(all), forKey: "connectors") } }
    @Published var tools: [String: [Tool]] = [:]
    @Published var state: [String: String] = [:]
    @Published var online = false
    /// Programs can be started only if one was there when the helper began.
    @Published private(set) var programs = false
    /// Tells the worker.
    var send: (String, [String: Any]) -> Void = { _, _ in }
    private let helper = Helper()
    /// What the model calls each tool, and where it is.
    private var names: [String: (connector: String, tool: String)] = [:]

    private var wanted: [Connector] { (web ? [.web] : []) + all.filter(\.on) }
    var needsReopening: Bool { !wanted.isEmpty && (!online || (!programs && wanted.contains(where: \.isProgram))) }

    /// Only called before the app locks itself offline, and only if something needs it.
    func launch(_ url: URL) {
        guard !wanted.isEmpty else { return }
        programs = wanted.contains(where: \.isProgram)
        helper.heard = { [weak self] in self?.heard($0) }
        helper.launch(url)
        online = helper.running
        helper.send(["begin": ["programs": programs]])
        wanted.forEach(connect)
    }
    private func connect(_ c: Connector) {
        guard online else { return }
        guard !c.isProgram || programs else { return }
        state[c.id] = "Connecting…"
        let kept = Connector.secrets(Secret.connector(c.id).read() ?? "", program: c.isProgram)
        if c.isProgram {
            let words = Connector.words(c.command)
            helper.send(["add": ["id": c.id, "command": words.first ?? "", "arguments": Array(words.dropFirst()), "environment": kept]])
        } else { helper.send(["add": ["id": c.id, "url": c.url, "headers": kept]]) }
    }
    private func drop(_ id: String) {
        helper.send(["remove": id])
        tools[id] = nil
        state[id] = nil
        // With nothing left to reach, nothing stays online.
        if online, wanted.isEmpty { helper.quit(); online = false; programs = false }
        tell()
    }
    func add(_ c: Connector, secrets: String) -> Bool {
        guard secrets.isEmpty || Secret.connector(c.id).save(secrets) else { return false }
        all.append(c)
        connect(c)
        return true
    }
    func remove(_ c: Connector) {
        all.removeAll { $0.id == c.id }
        _ = Secret.connector(c.id).save("")
        drop(c.id)
    }
    func turn(_ c: Connector, on: Bool) {
        guard let i = all.firstIndex(where: { $0.id == c.id }) else { return }
        all[i].on = on
        on ? connect(all[i]) : drop(c.id)
    }
    func trust(_ c: Connector, _ yes: Bool) {
        guard let i = all.firstIndex(where: { $0.id == c.id }) else { return }
        all[i].trusted = yes
        tell()
    }

    private func heard(_ e: [String: Any]) {
        switch e["event"] as? String {
        case "connector":
            guard let id = e["id"] as? String, wanted.contains(where: { $0.id == id }) else { return }
            if let list = e["tools"] as? [[String: Any]] {
                let found = list.compactMap { t in (t["name"] as? String).map { Tool(name: $0, about: t["about"] as? String ?? "", schema: t["schema"] as? [String: Any] ?? [:], reads: t["reads"] as? Bool ?? false) } }
                tools[id] = found
                state[id] = found.isEmpty ? "Connected, but it has no tools." : "Ready. \(found.count) \(found.count == 1 ? "tool" : "tools")."
            } else {
                tools[id] = nil
                state[id] = e["why"] as? String ?? "It can’t be reached."
            }
            tell()
        case "result":
            var answer = e
            answer["event"] = nil
            send("tool_result", answer)
        default: break
        }
    }
    /// The worker is told everything that can be used now.
    func tell() {
        names = [:]
        var list: [[String: Any]] = []
        for c in wanted {
            for t in tools[c.id] ?? [] {
                var name = t.name
                if names[name] != nil { name = c.name.lowercased().filter { $0.isASCII && ($0.isLetter || $0.isNumber) } + "_" + t.name }
                while names[name] != nil { name += "_" }
                names[name] = (c.id, t.name)
                list.append(["name": name, "from": c.name, "about": t.about, "schema": t.schema, "reads": t.reads, "trusted": c.trusted, "web": c.id == "web"])
            }
        }
        send("tools", ["tools": list])
    }
    /// From the worker: use this tool now.
    func use(_ e: [String: Any]) {
        let id = e["id"] ?? 0
        guard online, helper.running, let at = names[e["tool"] as? String ?? ""] else { return send("tool_result", ["id": id, "error": "That connector isn’t running."]) }
        helper.send(["call": ["id": id, "connector": at.connector, "tool": at.tool, "args": e["args"] ?? [:]]])
    }
    func stop() { helper.send(["stop": true]) }
}
