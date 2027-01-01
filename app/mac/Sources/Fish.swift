import Foundation
import Security

/// The way to the one helper that may go online, for the Fish Audio voice. It
/// has to start before this app locks itself offline, so turning the voice on
/// or off takes effect when Berkelium Dive reopens.
@MainActor
final class Fish {
    private var process: Process?, input: FileHandle?, pending = Data()
    var heard: (_ event: String, _ why: String, _ text: String?) -> Void = { _, _, _ in }
    var running: Bool { process?.isRunning ?? false }

    func launch(helper: URL) {
        let p = Process(), i = Pipe(), o = Pipe()
        p.executableURL = helper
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
    private func receive(_ data: Data) {
        pending.append(data)
        while let end = pending.firstIndex(of: 10) {
            let line = pending[pending.startIndex..<end]
            pending = Data(pending[pending.index(after: end)...])
            if let e = (try? JSONSerialization.jsonObject(with: line)) as? [String: String] { heard(e["event"] ?? "", e["why"] ?? "", e["text"]) }
        }
    }

    /// The key lives in the Mac's keychain, never in a file.
    enum Key {
        private static let item: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: "Berkelium Dive Fish Audio", kSecAttrAccount: "key"]
        static func read() -> String? {
            var out: CFTypeRef?
            guard SecItemCopyMatching(item.merging([kSecReturnData: true]) { a, _ in a } as CFDictionary, &out) == errSecSuccess, let data = out as? Data else { return nil }
            return String(data: data, encoding: .utf8)
        }
        static func save(_ key: String) -> Bool {
            SecItemDelete(item as CFDictionary)
            return key.isEmpty || SecItemAdd(item.merging([kSecValueData: Data(key.utf8)]) { a, _ in a } as CFDictionary, nil) == errSecSuccess
        }
    }
}
