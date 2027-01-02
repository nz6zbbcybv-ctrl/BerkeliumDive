// Connects to the tools the person added: MCP servers, either online ones or
// programs on this Mac. Web search is one of them. It runs only if the person
// turned on web search or added a connector.
//
// Unless they added a program, it is locked like the other online helpers: it
// can't read their files, write any, or start programs. A program they add
// needs to do those things, so then that lock is left off.
//   stdin   {"begin":{"programs":false}}   first, and once
//           {"add":{"id":…,"url":…,"headers":{…}}} or {"add":{"id":…,"command":…,"arguments":[…],"environment":{…}}}
//           {"remove":id}, {"call":{"id":…,"connector":…,"tool":…,"args":{…}}}, {"stop":true}
//   stdout  {"event":"connector","id":…,"tools":[{"name":…,"about":…,"schema":…,"reads":…}]} or {…,"why":…}
//           {"event":"result","id":…,"text":… or "error":…}
import Foundation

@_silgen_name("sandbox_init_with_parameters")
private func sandboxInit(_ profile: UnsafePointer<CChar>, _ flags: UInt64, _ parameters: UnsafePointer<UnsafePointer<CChar>?>?, _ error: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>?) -> Int32

typealias Object = [String: Any]
struct Problem: Error { let why: String; var code = 0 }

func tell(_ event: Object) {
    guard var line = try? JSONSerialization.data(withJSONObject: event) else { return }
    line.append(10)
    FileHandle.standardOutput.write(line)
}
func object(_ data: Data) -> Object? { (try? JSONSerialization.jsonObject(with: data)) as? Object }

func lock() {
    #if TESTING // Never in the app: lets the tests stand in for a server.
    let ports = "(allow network-outbound (remote tcp \"localhost:*\"))"
    #else
    let ports = ""
    #endif
    let home = NSHomeDirectory().replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
    let profile = """
    (version 1)(allow default)(deny network*)
    (allow network-outbound (remote tcp "*:443") (literal "/private/var/run/mDNSResponder"))\(ports)
    (deny file-write* (subpath "/"))(allow file-write* (literal "/dev/null"))
    (deny file-read-data (subpath "\(home)"))(deny file-read-data (subpath "/Volumes"))
    (deny process-exec*)(deny process-fork)
    """
    guard sandboxInit(profile, 0, nil, nil) == 0 else { exit(2) }
}

/// One way to reach a server: send a message, and get the answer to it.
@MainActor
protocol Road: AnyObject {
    /// The newer protocol has no greeting. Each message says it all instead.
    var modern: Bool { get set }
    func ask(_ message: Object, id: Int) async throws -> Object
    func note(_ message: Object) async
    func close()
}

let current = "2025-11-25", newer = "2026-07-28"

@MainActor
final class Web: NSObject, Road, URLSessionTaskDelegate {
    let url: URL, headers: [String: String]
    var modern = false
    private var visit: String?
    private lazy var session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.urlCache = nil
        c.httpCookieStorage = nil
        c.httpShouldSetCookies = false
        c.timeoutIntervalForRequest = 60
        c.timeoutIntervalForResource = 120
        return URLSession(configuration: c, delegate: self, delegateQueue: nil)
    }()
    init(_ url: URL, _ headers: [String: String]) { self.url = url; self.headers = headers }
    // A key must not follow a redirect to somewhere else.
    nonisolated func urlSession(_ s: URLSession, task: URLSessionTask, willPerformHTTPRedirection r: HTTPURLResponse, newRequest: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) { completionHandler(nil) }

    private func request(_ message: Object) -> URLRequest {
        var r = URLRequest(url: url)
        r.httpMethod = "POST"
        for (k, v) in headers { r.setValue(v, forHTTPHeaderField: k) }
        r.setValue("application/json", forHTTPHeaderField: "Content-Type")
        r.setValue("application/json, text/event-stream", forHTTPHeaderField: "Accept")
        let method = message["method"] as? String ?? ""
        if method != "initialize" { r.setValue(modern ? newer : current, forHTTPHeaderField: "MCP-Protocol-Version") }
        if modern {
            r.setValue(method, forHTTPHeaderField: "Mcp-Method")
            if let name = (message["params"] as? Object)?["name"] as? String { r.setValue(name, forHTTPHeaderField: "Mcp-Name") }
        } else if let visit { r.setValue(visit, forHTTPHeaderField: "Mcp-Session-Id") }
        r.httpBody = try? JSONSerialization.data(withJSONObject: message)
        return r
    }
    func ask(_ message: Object, id: Int) async throws -> Object {
        let (bytes, response) = try await session.bytes(for: request(message))
        guard let http = response as? HTTPURLResponse else { throw Problem(why: "It can’t be reached.") }
        if message["method"] as? String == "initialize" { visit = http.value(forHTTPHeaderField: "Mcp-Session-Id") }
        let events = http.value(forHTTPHeaderField: "Content-Type")?.hasPrefix("text/event-stream") ?? false
        var whole = Data(), event = ""
        if events, http.statusCode == 200 {
            for try await line in bytes.lines where line.hasPrefix("data:") {
                // An event may be spread over several lines.
                let part = String(line.dropFirst(5))
                if let m = object(Data(part.utf8)) { event = ""; if m["id"] as? Int == id, m["method"] == nil { return m }; continue }
                event += part + "\n"
                guard event.utf8.count < 8_000_000 else { break }
                if let m = object(Data(event.utf8)) { event = ""; if m["id"] as? Int == id, m["method"] == nil { return m } }
            }
            throw Problem(why: "It ended without answering.")
        }
        for try await b in bytes { whole.append(b); if whole.count > 8_000_000 { throw Problem(why: "It sent too much.") } }
        if let m = object(whole), m["result"] != nil || m["error"] is Object { return m }
        switch http.statusCode {
        case 200..<300: throw Problem(why: "It gave an answer I can’t read.")
        case 300..<400: throw Problem(why: "That address points somewhere else. Use the final address.")
        case 401, 403: throw Problem(why: "It wants a key, or didn’t accept this one.", code: http.statusCode)
        case 429: throw Problem(why: "It is getting too many requests right now.")
        default: throw Problem(why: "It had a problem (\(http.statusCode)).", code: http.statusCode)
        }
    }
    func note(_ message: Object) async { _ = try? await session.data(for: request(message)) }
    func close() { session.invalidateAndCancel() }
}

@MainActor
final class Program: Road {
    var modern = false
    private let process = Process(), input = Pipe(), output = Pipe()
    private var pending = Data()
    private var waiting: [Int: CheckedContinuation<Object, Error>] = [:]

    init(_ command: String, _ arguments: [String], _ environment: [String: String]) throws {
        let mine = ProcessInfo.processInfo.environment
        // An app opened from the Dock isn't told where such programs usually are.
        var e = ["PATH": "/opt/homebrew/bin:/usr/local/bin:\(NSHomeDirectory())/.local/bin:/usr/bin:/bin:/usr/sbin:/sbin"]
        for k in ["HOME", "USER", "LOGNAME", "TMPDIR", "LANG", "SHELL"] { e[k] = mine[k] }
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = [command] + arguments
        process.environment = e.merging(environment) { _, theirs in theirs }
        process.currentDirectoryURL = FileManager.default.homeDirectoryForCurrentUser
        process.standardInput = input
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        output.fileHandleForReading.readabilityHandler = { [weak self] h in
            let data = h.availableData
            if data.isEmpty { h.readabilityHandler = nil }
            DispatchQueue.main.async { MainActor.assumeIsolated { data.isEmpty ? self?.ended() : self?.receive(data) } }
        }
        do { try process.run() } catch { throw Problem(why: "The program couldn’t be started.") }
    }
    private func ended() {
        for w in waiting.values { w.resume(throwing: Problem(why: "The program stopped. Check its command.")) }
        waiting = [:]
    }
    private func receive(_ data: Data) {
        pending.append(data)
        if pending.count > 16_000_000 { return close() }
        while let end = pending.firstIndex(of: 10) {
            let m = object(pending[pending.startIndex..<end])
            pending = Data(pending[pending.index(after: end)...])
            guard let m else { continue }
            if m["method"] != nil {
                // It may ask whether we are still here. Nothing else is offered.
                if let id = m["id"] { send(m["method"] as? String == "ping" ? ["jsonrpc": "2.0", "id": id, "result": Object()] : ["jsonrpc": "2.0", "id": id, "error": ["code": -32601, "message": "Not offered"]]) }
            } else if let id = m["id"] as? Int { waiting.removeValue(forKey: id)?.resume(returning: m) }
        }
    }
    private func send(_ m: Object) {
        guard process.isRunning, var data = try? JSONSerialization.data(withJSONObject: m, options: .withoutEscapingSlashes) else { return }
        data.append(10)
        try? input.fileHandleForWriting.write(contentsOf: data)
    }
    func ask(_ message: Object, id: Int) async throws -> Object {
        guard process.isRunning else { throw Problem(why: "The program stopped. Check its command.") }
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { c in
                if Task.isCancelled { return c.resume(throwing: CancellationError()) }
                waiting[id] = c
                send(message)
            }
        } onCancel: {
            Task { @MainActor in
                guard let w = self.waiting.removeValue(forKey: id) else { return }
                self.send(["jsonrpc": "2.0", "method": "notifications/cancelled", "params": ["requestId": id]])
                w.resume(throwing: CancellationError())
            }
        }
    }
    func note(_ message: Object) async { send(message) }
    func close() {
        try? input.fileHandleForWriting.close()
        let p = process
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { if p.isRunning { p.terminate() } }
    }
    func endNow() { try? input.fileHandleForWriting.close(); if process.isRunning { process.terminate() } }
}

@MainActor
final class Server {
    let id: String, road: Road
    private var count = 0
    init(_ id: String, _ road: Road) { self.id = id; self.road = road }

    private func ask(_ method: String, _ params: Object, within seconds: Double) async throws -> Object {
        count += 1
        let n = count
        var params = params
        if road.modern { params["_meta"] = ["io.modelcontextprotocol/protocolVersion": newer, "io.modelcontextprotocol/clientInfo": Server.me, "io.modelcontextprotocol/clientCapabilities": Object()] as Object }
        let message: Object = ["jsonrpc": "2.0", "id": n, "method": method, "params": params]
        let work = Task { try await road.ask(message, id: n) }
        let clock = Task { try await Task.sleep(nanoseconds: UInt64(seconds * 1e9)); work.cancel() }
        defer { clock.cancel() }
        let reply: Object
        do { reply = try await withTaskCancellationHandler { try await work.value } onCancel: { work.cancel() } } catch let p as Problem { throw p } catch {
            if Task.isCancelled { throw Problem(why: "Stopped.") }
            throw Problem(why: work.isCancelled || (error as? URLError)?.code == .timedOut ? "It took too long." : "It can’t be reached.")
        }
        if let e = reply["error"] as? Object { throw Problem(why: String((e["message"] as? String ?? "It had a problem.").prefix(300)), code: e["code"] as? Int ?? -1) }
        return reply["result"] as? Object ?? [:]
    }
    static let me: Object = ["name": "Berkelium Dive", "version": "0.1.0"]

    private func greet() async throws {
        road.modern = false
        do {
            // A program may have to be fetched by its own installer first.
            _ = try await ask("initialize", ["protocolVersion": current, "capabilities": Object(), "clientInfo": Server.me], within: 90)
            await road.note(["jsonrpc": "2.0", "method": "notifications/initialized"])
        } catch let p as Problem where p.code < 0 || p.code == 400 || p.code == 404 {
            road.modern = true // Newer servers know no greeting.
        }
    }
    func tools() async throws -> [Object] {
        try await greet()
        var all: [Object] = [], next: String?
        for _ in 0..<20 {
            let r = try await ask("tools/list", next.map { ["cursor": $0] } ?? [:], within: 30)
            all += r["tools"] as? [Object] ?? []
            next = r["nextCursor"] as? String
            if next == nil || all.count >= 300 { break }
        }
        return all.prefix(300).compactMap { t in
            guard let name = t["name"] as? String, !name.isEmpty, name.count <= 128 else { return nil }
            return ["name": name, "about": String((t["description"] as? String ?? t["title"] as? String ?? "").prefix(1500)), "schema": t["inputSchema"] as? Object ?? [:],
                    "reads": (t["annotations"] as? Object)?["readOnlyHint"] as? Bool ?? false]
        }
    }
    func call(_ tool: String, _ args: Object) async throws -> String {
        let r: Object
        do { r = try await ask("tools/call", ["name": tool, "arguments": args], within: 90) } catch let p as Problem where p.code == 404 {
            try await greet() // It forgot us. Nothing was done yet, so asking again is safe.
            r = try await ask("tools/call", ["name": tool, "arguments": args], within: 90)
        }
        if r["resultType"] as? String == "input_required" { throw Problem(why: "It wants more details in a way I can’t give yet.") }
        var parts = (r["content"] as? [Object] ?? []).compactMap { c -> String? in
            switch c["type"] as? String {
            case "text": return c["text"] as? String
            case "resource": return (c["resource"] as? Object)?["text"] as? String
            case "resource_link": return "\(c["name"] as? String ?? "Link"): \(c["uri"] as? String ?? "")"
            case "image", "audio": return "(It sent \(c["type"] as? String == "image" ? "a picture" : "a sound"), which I can’t show.)"
            default: return nil
            }
        }
        if parts.isEmpty, let s = r["structuredContent"], let d = try? JSONSerialization.data(withJSONObject: s) { parts = [String(decoding: d, as: UTF8.self)] }
        let text = String(parts.joined(separator: "\n").prefix(24000))
        if r["isError"] as? Bool == true { throw Problem(why: text.isEmpty ? "It failed." : String(text.prefix(600))) }
        return text.isEmpty ? "It worked, and said nothing." : text
    }
}

@MainActor
final class Switchboard {
    private var servers: [String: Server] = [:]
    private var running: [Int: Task<Void, Never>] = [:]
    private var programs = false

    func begin(_ m: Object) {
        programs = m["programs"] as? Bool ?? false
        if !programs { lock() }
    }
    func add(_ m: Object) {
        guard let id = m["id"] as? String else { return }
        remove(id)
        func no(_ why: String) { tell(["event": "connector", "id": id, "why": why]) }
        let road: Road
        if let address = m["url"] as? String {
            guard let u = URL(string: address), Switchboard.safe(u) else { return no("The address must start with https://") }
            road = Web(u, m["headers"] as? [String: String] ?? [:])
        } else if let command = m["command"] as? String, !command.isEmpty {
            guard programs else { return no("Reopen Berkelium Dive to start this program.") }
            do { road = try Program(command, m["arguments"] as? [String] ?? [], m["environment"] as? [String: String] ?? [:]) } catch { return no((error as? Problem)?.why ?? "") }
        } else { return }
        let server = Server(id, road)
        servers[id] = server
        Task {
            do {
                let tools = try await server.tools()
                if servers[id] === server { tell(["event": "connector", "id": id, "tools": tools]) }
            } catch { if servers[id] === server { no((error as? Problem)?.why ?? "It can’t be reached.") } }
        }
    }
    static func safe(_ u: URL) -> Bool {
        #if TESTING
        if u.host == "localhost" { return true }
        #endif
        return u.scheme == "https" && u.host != nil && u.user == nil && (u.port ?? 443) == 443
    }
    func remove(_ id: String) { servers.removeValue(forKey: id)?.road.close() }
    func call(_ m: Object) {
        guard let n = m["id"] as? Int else { return }
        guard let server = servers[m["connector"] as? String ?? ""], let tool = m["tool"] as? String else { return tell(["event": "result", "id": n, "error": "That connector isn’t running."]) }
        running[n] = Task {
            do { tell(["event": "result", "id": n, "text": try await server.call(tool, m["args"] as? Object ?? [:])]) } catch { tell(["event": "result", "id": n, "error": (error as? Problem)?.why ?? "It can’t be reached."]) }
            running[n] = nil
        }
    }
    func stop() { running.values.forEach { $0.cancel() } }
    func end() { for s in servers.values { (s.road as? Program)?.endNow() } }
}

signal(SIGPIPE, SIG_IGN)
// The lock depends on what it is told first.
guard let first = readLine(), let m = object(Data(first.utf8)), let begin = m["begin"] as? Object else { exit(2) }
let board = MainActor.assumeIsolated { Switchboard() }
MainActor.assumeIsolated { board.begin(begin) }
Thread.detachNewThread {
    while let line = readLine() {
        guard let m = object(Data(line.utf8)) else { continue }
        DispatchQueue.main.async { MainActor.assumeIsolated {
            if let a = m["add"] as? Object { board.add(a) }
            else if let id = m["remove"] as? String { board.remove(id) }
            else if let c = m["call"] as? Object { board.call(c) }
            else if m["stop"] != nil { board.stop() }
        } }
    }
    DispatchQueue.main.async { MainActor.assumeIsolated { board.end() }; exit(0) } // The window closed.
}
RunLoop.main.run()
