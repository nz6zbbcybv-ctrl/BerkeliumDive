// Asks an online model, at a company the person chose and with their own key.
// It runs only if they turned online models on. It is given each question and
// the keys, and nothing else: it can't read their files, write any, or start
// programs. Each key is sent only to the company it belongs to, and no
// redirect is followed.
//   stdin   {"set":"openai","key":…,"address":…}   an empty key forgets it
//           {"list":"openai"}
//           {"think":{"id":…,"provider":…,"model":…,"system":…,"user":…,"most":…,"picture":{"type":…,"data":…}}}
//           {"stop":true}
//   stdout  {"event":"models","provider":…,"models":[{"id":…,"name":…,"sees":…}]}, {"event":"no_models","provider":…,"why":…}
//           {"event":"thought","id":…,"text":… or "error":…}
import Foundation

@_silgen_name("sandbox_init_with_parameters")
private func sandboxInit(_ profile: UnsafePointer<CChar>, _ flags: UInt64, _ parameters: UnsafePointer<UnsafePointer<CChar>?>?, _ error: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>?) -> Int32

#if TESTING // Never in the app: lets the tests stand in for the companies.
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

func tell(_ event: [String: Any]) {
    guard var line = try? JSONSerialization.data(withJSONObject: event) else { return }
    line.append(10)
    FileHandle.standardOutput.write(line)
}

enum Company: String {
    case openai, anthropic, google, openrouter, other
    var name: String { ["openai": "OpenAI", "anthropic": "Anthropic", "google": "Google", "openrouter": "OpenRouter", "other": "The online service"][rawValue]! }
    var base: String {
        #if TESTING
        if let b = ProcessInfo.processInfo.environment["BASE"] { return b + "/" + rawValue }
        #endif
        return ["openai": "https://api.openai.com/v1", "anthropic": "https://api.anthropic.com/v1", "google": "https://generativelanguage.googleapis.com/v1beta/openai", "openrouter": "https://openrouter.ai/api/v1", "other": ""][rawValue]!
    }
}

struct Problem: Error { let why: String }

/// Everything here runs on the main queue.
@MainActor
final class Asker: NSObject, URLSessionTaskDelegate {
    private var keys: [Company: (key: String, base: String)] = [:]
    /// Models that refused to be told how hard to think.
    private var plain: Set<String> = []
    private var thinking: Task<Void, Never>?
    private lazy var session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.urlCache = nil
        c.httpCookieStorage = nil
        c.httpShouldSetCookies = false
        c.timeoutIntervalForRequest = 60
        c.timeoutIntervalForResource = 120
        return URLSession(configuration: c, delegate: self, delegateQueue: nil)
    }()

    nonisolated func urlSession(_ s: URLSession, task: URLSessionTask, willPerformHTTPRedirection r: HTTPURLResponse, newRequest: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) { completionHandler(nil) }

    func set(_ company: Company, _ key: String, _ address: String) {
        var base = company.base
        if company == .other {
            base = address
            while base.hasSuffix("/") { base.removeLast() }
            #if !TESTING
            guard let u = URL(string: base), u.scheme == "https", u.host != nil, u.port == nil || u.port == 443, u.user == nil else {
                keys[company] = nil
                if !key.isEmpty { tell(["event": "no_models", "provider": company.rawValue, "why": "The address must start with https://"]) }
                return
            }
            #endif
        }
        keys[company] = key.isEmpty ? nil : (key, base)
    }

    private func call(_ company: Company, _ path: String, _ body: [String: Any]? = nil) async throws -> [String: Any] {
        guard let (key, base) = keys[company] else { throw Problem(why: "\(company.name) has no key. Add one in Settings.") }
        guard let url = URL(string: base + path) else { throw Problem(why: "That address doesn’t work.") }
        var r = URLRequest(url: url)
        if company == .anthropic {
            r.setValue(key, forHTTPHeaderField: "x-api-key")
            r.setValue("2026-10-21", forHTTPHeaderField: "anthropic-version")
        } else {
            r.setValue("Bearer " + key, forHTTPHeaderField: "Authorization")
        }
        if let body {
            r.httpMethod = "POST"
            r.setValue("application/json", forHTTPHeaderField: "Content-Type")
            r.httpBody = try JSONSerialization.data(withJSONObject: body)
        }
        for last in [false, true] {
            let data: Data, code: Int
            do {
                let (d, response) = try await session.data(for: r)
                (data, code) = (d, (response as? HTTPURLResponse)?.statusCode ?? 0)
            } catch {
                if Task.isCancelled { throw CancellationError() }
                throw Problem(why: (error as? URLError)?.code == .timedOut ? "\(company.name) took too long to answer." : "\(company.name) can’t be reached.")
            }
            let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
            if code == 200, let json, json["error"] == nil || json["error"] is NSNull { return json }
            // Busy for a moment. Anything else would fail the same way again.
            if !last, [429, 500, 502, 503, 529].contains(code) {
                try await Task.sleep(nanoseconds: 1_200_000_000)
                continue
            }
            throw Refusal(code: code, said: Asker.said(json), company: company)
        }
        throw Problem(why: "\(company.name) didn’t answer.")
    }

    struct Refusal: Error {
        let code: Int, said: String, company: Company
        var why: String {
            let c = company.name, more = said.isEmpty ? "" : " It said: \(said)"
            switch code {
            case 401: return "\(c) didn’t accept the key."
            case 402: return "The \(c) account is out of credit."
            case 403: return "\(c) doesn’t allow this key to do that.\(more)"
            case 404: return "\(c) doesn’t have this model for your key."
            case 429: return "\(c) is limiting this key right now, or it is out of credit.\(more)"
            case 300..<400: return "\(c) sent the request elsewhere, and I don’t follow that. Check the address."
            case 500...: return "\(c) is having trouble right now."
            default: return "\(c) refused the request.\(more)"
            }
        }
    }

    /// The company's own explanation, kept short.
    private static func said(_ json: [String: Any]?) -> String {
        let error = json?["error"]
        let text = (error as? [String: Any])?["message"] as? String ?? error as? String ?? ""
        return String(text.replacingOccurrences(of: "\n", with: " ").prefix(200))
    }
    static func reason(_ error: Error) -> String { (error as? Refusal)?.why ?? (error as? Problem)?.why ?? "The online model didn’t answer." }

    // MARK: Which models there are

    func list(_ company: Company) {
        Task {
            do {
                // This one shows its list to anybody, so the key is tried first.
                if company == .openrouter { _ = try await call(company, "/key") }
                let json = try await call(company, company == .anthropic ? "/models?limit=1000" : "/models")
                let found = Asker.models(company, json["data"] as? [[String: Any]] ?? [])
                if found.isEmpty { throw Problem(why: "\(company.name) listed no models that can chat.") }
                tell(["event": "models", "provider": company.rawValue, "models": found])
            } catch { tell(["event": "no_models", "provider": company.rawValue, "why": Asker.reason(error)]) }
        }
    }

    /// Only the ones that can hold a conversation, newest first.
    private static func models(_ company: Company, _ all: [[String: Any]]) -> [[String: Any]] {
        func has(_ id: String, _ words: [String]) -> Bool { words.contains { id.contains($0) } }
        let ids = Set(all.compactMap { $0["id"] as? String })
        let kept: [(made: Double, [String: Any])] = all.compactMap { m in
            guard var id = m["id"] as? String else { return nil }
            var name = id, sees = true
            switch company {
            case .openai:
                guard id.hasPrefix("gpt-") || id.hasPrefix("chatgpt-") || id.range(of: "^o[0-9]", options: .regularExpression) != nil,
                      !has(id, ["audio", "realtime", "image", "tts", "transcribe", "search", "instruct", "gpt-3", "deep-research"]) else { return nil }
                // A dated copy of one that is also on the list.
                if let d = id.range(of: "-[0-9]{4}-[0-9]{2}-[0-9]{2}$", options: .regularExpression), ids.contains(String(id[..<d.lowerBound])) { return nil }
            case .anthropic:
                name = m["display_name"] as? String ?? id
            case .google:
                if id.hasPrefix("models/") { id = String(id.dropFirst(7)) }
                guard id.hasPrefix("gemini"), !has(id, ["embedding", "image", "tts", "audio", "live", "robotics", "computer-use"]) else { return nil }
                name = id
            case .openrouter:
                name = m["name"] as? String ?? id
                let a = m["architecture"] as? [String: Any]
                guard (a?["output_modalities"] as? [String] ?? ["text"]).contains("text") else { return nil }
                sees = (a?["input_modalities"] as? [String] ?? []).contains("image")
            case .other: break
            }
            return ((m["created"] as? NSNumber)?.doubleValue ?? 0, ["id": id, "name": name, "sees": sees])
        }
        // The sort keeps the company's own order where there are no dates.
        return kept.enumerated().sorted { ($1.element.made, $0.offset) < ($0.element.made, $1.offset) }.map(\.element.1)
    }

    // MARK: Asking

    func stop() {
        thinking?.cancel()
        thinking = nil
    }

    func think(_ q: [String: Any]) {
        stop()
        let id = q["id"] as? Int ?? 0
        guard let company = Company(rawValue: q["provider"] as? String ?? ""), let model = q["model"] as? String else { return tell(["event": "thought", "id": id, "error": "No online model is chosen."]) }
        thinking = Task {
            do {
                let text = try await answer(company, model, q)
                if !Task.isCancelled { tell(["event": "thought", "id": id, "text": text]) }
            } catch {
                if !Task.isCancelled { tell(["event": "thought", "id": id, "error": Asker.reason(error)]) }
            }
        }
    }

    private func answer(_ company: Company, _ model: String, _ q: [String: Any]) async throws -> String {
        let (path, body, effort) = Asker.request(company, model, q)
        let who = company.rawValue + "/" + model
        if plain.contains(who) { return try Asker.text(company, try await call(company, path, body)) }
        do {
            return try Asker.text(company, try await call(company, path, body.merging(effort) { $1 }))
        } catch let refused as Refusal where refused.code == 400 && !effort.isEmpty {
            // Older models can't be told to think less. Ask without that.
            let text = try Asker.text(company, try await call(company, path, body))
            plain.insert(who)
            return text
        }
    }

    /// The request, and the part that asks for a quick answer.
    private static func request(_ company: Company, _ model: String, _ q: [String: Any]) -> (String, [String: Any], [String: Any]) {
        let system = q["system"] as? String ?? "", user = q["user"] as? String ?? "", most = q["most"] as? Int ?? 3000
        let picture = q["picture"] as? [String: Any], type = picture?["type"] as? String ?? "image/jpeg", data = picture?["data"] as? String ?? ""
        if company == .anthropic {
            var content: [[String: Any]] = [["type": "text", "text": user]]
            if picture != nil { content.insert(["type": "image", "source": ["type": "base64", "media_type": type, "data": data]], at: 0) }
            return ("/messages", ["model": model, "max_tokens": most, "system": [["type": "text", "text": system, "cache_control": ["type": "ephemeral"]] as [String: Any]], "messages": [["role": "user", "content": content] as [String: Any]]], ["output_config": ["effort": "low"]])
        }
        var content: Any = user
        if picture != nil { content = [["type": "image_url", "image_url": ["url": "data:\(type);base64,\(data)"]], ["type": "text", "text": user]] as [[String: Any]] }
        let messages: [[String: Any]] = [["role": "system", "content": system], ["role": "user", "content": content]]
        let body: [String: Any] = ["model": model, "messages": messages, company == .openai ? "max_completion_tokens" : "max_tokens": most]
        switch company {
        case .openrouter: return ("/chat/completions", body, ["reasoning": ["effort": "low"]])
        case .other: return ("/chat/completions", body, [:])
        default: return ("/chat/completions", body, ["reasoning_effort": "low"])
        }
    }

    private static func text(_ company: Company, _ json: [String: Any]) throws -> String {
        var text = "", ended = ""
        if company == .anthropic {
            ended = json["stop_reason"] as? String ?? ""
            text = (json["content"] as? [[String: Any]] ?? []).filter { $0["type"] as? String == "text" }.compactMap { $0["text"] as? String }.joined()
        } else {
            let choice = (json["choices"] as? [[String: Any]])?.first, message = choice?["message"] as? [String: Any]
            ended = choice?["finish_reason"] as? String ?? ""
            text = message?["content"] as? String ?? (message?["content"] as? [[String: Any]] ?? []).compactMap { $0["text"] as? String }.joined()
            if let no = message?["refusal"] as? String, !no.isEmpty { ended = "refusal" }
        }
        if ended == "refusal" || ended == "content_filter" { throw Problem(why: "\(company.name)’s model declined to help with this.") }
        // Half an answer could be half an action.
        if ended == "length" || ended == "max_tokens" { throw Problem(why: "The answer from \(company.name) was too long and got cut off.") }
        if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { throw Problem(why: "\(company.name) sent an empty answer.") }
        return text
    }
}

let asker = MainActor.assumeIsolated { Asker() }
Thread.detachNewThread {
    while let line = readLine() {
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                guard let m = (try? JSONSerialization.jsonObject(with: Data(line.utf8))) as? [String: Any] else { return }
                if let c = (m["set"] as? String).flatMap(Company.init) { asker.set(c, m["key"] as? String ?? "", m["address"] as? String ?? "") }
                else if let c = (m["list"] as? String).flatMap(Company.init) { asker.list(c) }
                else if let q = m["think"] as? [String: Any] { asker.think(q) }
                else if m["stop"] != nil { asker.stop() }
            }
        }
    }
    exit(0) // The window closed.
}
RunLoop.main.run()
