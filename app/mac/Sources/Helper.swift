import Foundation
import Security

/// The way to a helper that may go online. Each has to start before this app
/// locks itself offline, so turning one on takes effect when Berkelium Dive
/// reopens.
@MainActor
final class Helper {
    private var process: Process?, input: FileHandle?, pending = Data()
    var heard: ([String: Any]) -> Void = { _ in }
    var running: Bool { process?.isRunning ?? false }

    func launch(_ helper: URL, _ arguments: [String] = []) {
        let p = Process(), i = Pipe(), o = Pipe()
        p.executableURL = helper
        p.arguments = arguments
        p.standardInput = i
        p.standardOutput = o
        p.standardError = FileHandle.nullDevice
        o.fileHandleForReading.readabilityHandler = { h in
            let data = h.availableData
            if data.isEmpty { h.readabilityHandler = nil }
            DispatchQueue.main.async { MainActor.assumeIsolated { self.receive(data) } }
        }
        guard (try? p.run()) != nil else { return }
        process = p
        input = i.fileHandleForWriting
    }
    func send(_ message: [String: Any]) {
        guard running, var data = try? JSONSerialization.data(withJSONObject: message) else { return }
        data.append(10)
        try? input?.write(contentsOf: data)
    }
    /// Ends it. It can't come back until the app reopens.
    func quit() { process?.terminate() }
    private func receive(_ data: Data) {
        pending.append(data)
        while let end = pending.firstIndex(of: 10) {
            let line = pending[pending.startIndex..<end]
            pending = Data(pending[pending.index(after: end)...])
            if let e = (try? JSONSerialization.jsonObject(with: line)) as? [String: Any] { heard(e) }
        }
    }
}

/// A key in the Mac's keychain, never in a file.
struct Secret {
    let service: String, account: String
    static let fish = Secret(service: "Berkelium Dive Fish Audio", account: "key")
    static func online(_ company: String) -> Secret { Secret(service: "Berkelium Dive Online Models", account: company) }

    private var item: [CFString: Any] { [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: account] }
    func read() -> String? {
        var out: CFTypeRef?
        guard SecItemCopyMatching(item.merging([kSecReturnData: true]) { a, _ in a } as CFDictionary, &out) == errSecSuccess, let data = out as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }
    func save(_ key: String) -> Bool {
        SecItemDelete(item as CFDictionary)
        return key.isEmpty || SecItemAdd(item.merging([kSecValueData: Data(key.utf8)]) { a, _ in a } as CFDictionary, nil) == errSecSuccess
    }
}

/// Companies whose models can be used with the person's own key.
enum Company: String, CaseIterable, Identifiable {
    case openai, anthropic, google, openrouter, other
    var id: String { rawValue }
    var name: String { ["openai": "OpenAI", "anthropic": "Anthropic", "google": "Google", "openrouter": "OpenRouter", "other": "Other"][rawValue]! }
    /// Where its keys are made.
    var keys: String { ["openai": "platform.openai.com/api-keys", "anthropic": "platform.claude.com", "google": "aistudio.google.com", "openrouter": "openrouter.ai/keys", "other": ""][rawValue]! }
}

/// A model at one of them.
struct Remote: Codable, Identifiable, Hashable {
    let company: String, model: String, name: String, sees: Bool
    var id: String { company + "|" + model }
}
