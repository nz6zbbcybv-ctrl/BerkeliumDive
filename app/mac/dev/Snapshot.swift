// Draws each state of the window to a PNG, for checking the design without
// touching the screen. See scripts/snapshots.sh.
import AppKit
import SwiftUI

@main
enum Snapshot {
    @MainActor static func main() {
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        Glass.plain = true
        let out = CommandLine.arguments[1]
        Look.scale = 1.25
        func picture<V: View>(_ name: String, _ view: V, dark: Bool) {
            let host = NSHostingView(rootView: view.environment(\.colorScheme, dark ? .dark : .light))
            host.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
            host.frame.size = host.fittingSize
            let w = NSWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
            w.contentView = host
            host.layoutSubtreeIfNeeded()
            RunLoop.main.run(until: Date().addingTimeInterval(0.25))
            let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(host.bounds.width) * 2, pixelsHigh: Int(host.bounds.height) * 2, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
            rep.size = host.bounds.size
            host.cacheDisplay(in: host.bounds, to: rep)
            try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: "\(out)/\(name).png"))
        }
        func sample(_ set: (Engine) -> Void) -> Engine {
            // Each picture starts from fresh settings. These are this tool's own.
            UserDefaults.standard.removePersistentDomain(forName: ProcessInfo.processInfo.processName)
            let e = Engine()
            e.known = true
            e.models = [.init(name: "qwen3-coder:30b", path: "a", gigabytes: 18.6)]
            e.model = "a"
            e.scale = Look.scale
            set(e)
            return e
        }
        func state(_ name: String, dark: Bool = true, _ set: (Engine) -> Void) {
            let sky = dark ? [Color(hex: 0x05060a), Color(hex: 0x14161c)] : [Color(hex: 0x6fb7dd), Color(hex: 0xe79fb4)]
            picture(name, Panel(engine: sample(set)).background(LinearGradient(colors: sky, startPoint: .top, endPoint: .bottom)), dark: dark)
        }
        func working(_ e: Engine) {
            e.goal = "Move the invoice PDFs from Downloads into Taxes"
            e.mode = .working
            e.steps = ["Open Finder", "Go to Downloads", "Select the four invoice PDFs"].enumerated().map { .init(id: $0, note: $1) }
        }
        state("1-type") { _ in }
        state("1-type-light", dark: false) { _ in }
        state("1-full") { $0.access = .full }
        let far = Remote(company: "openai", model: "m", name: "Example model", sees: true)
        func away(_ e: Engine) { e.online = true; e.cloudOnline = true; e.keyed = [.openai]; e.remotes = [.openai: [far]]; e.picked = far; e.cloudState = [.openai: "Your key works."] }
        state("1-online", away)
        state("1-online-typed", dark: false) { away($0); $0.goal = "Rename this file to Taxes 2026" }
        state("1-chat-light", dark: false) { $0.access = .chat; $0.goal = "What does this page say?" }
        state("2-task", working)
        state("3-plan", dark: false) { working($0); $0.question = .init(kind: .plan, text: "1. Open Finder\n2. Go to Downloads\n3. Move the invoice PDFs into Taxes") }
        state("2-talk") { $0.talking = true; $0.mode = .listening }
        state("2-talk-light", dark: false) { working($0); $0.talking = true }
        state("3-approve", dark: false) { working($0); $0.question = .init(kind: .approve, text: "Choose “Move to Trash” in Finder?") }
        state("3-replace") { working($0); $0.question = .init(kind: .approve, text: "Replace what is written in TextEdit?\nNow: Dear Sam, Thank you for the book. Best, Alex\nThen: See you soon. Best,") }
        state("4-ask") { working($0); $0.question = .init(kind: .detail, text: "What is your landlord’s email address?") }
        state("5-done-light", dark: false) { working($0); $0.mode = .idle; $0.goal = ""; $0.message = "The folder is ready." }
        state("5-done") { working($0); $0.mode = .idle; $0.goal = ""; $0.message = "Four invoices are now in Taxes. Downloads has no other PDFs." }
        state("6-long") { $0.goal = "Find all the GST files in my Downloads folder and copy them to the Nudge folder on my Desktop" }
        let back = Color(nsColor: .windowBackgroundColor)
        picture("7-setup", Setup(engine: sample { $0.accessibility = false }) {}.background(back), dark: false)
        picture("8-settings", Settings(engine: sample { _ in }).background(back), dark: false)
        picture("8-settings-fish", Settings(engine: sample { $0.talk = .fish; $0.fishOnline = true }, page: .voice).background(back), dark: false)
        picture("8-settings-voice", Settings(engine: sample { _ in }, page: .voice).background(back), dark: false)
        picture("8-settings-tools", Settings(engine: sample { _ in }, page: .tools).background(back), dark: false)
        picture("8-settings-tools-used", Settings(engine: sample {
            $0.box.web = true; $0.box.online = true; $0.skills = ["meeting-notes", "weekly-report"]
            $0.box.all = [Connector(id: "a", name: "My notes", url: "https://example.com/mcp"), Connector(id: "b", name: "Files", command: "npx -y some-mcp-server", on: false)]
            $0.box.state = ["web": "Ready. 2 tools.", "a": "Ready. 12 tools."]
        }, page: .tools).background(back), dark: false)
        picture("8-settings-tools-add", Form { Tools(engine: sample { _ in }, box: Toolbox(), adding: .program) }.formStyle(.grouped).frame(width: 480, height: 640).background(back), dark: false)
        picture("8-settings-privacy", Settings(engine: sample { $0.box.online = true; $0.fishOnline = true }, page: .privacy).background(back), dark: false)
        picture("8-settings-online", Settings(engine: sample(away)).background(back), dark: false)
        picture("8-settings-online-new", Settings(engine: sample { $0.online = true; $0.cloudOnline = true; $0.company = .other }).background(back), dark: false)
        picture("8-settings-smaller", Settings(engine: sample { $0.models.append(.init(name: "qwen2.5:14b-instruct", path: "b", gigabytes: 9)); $0.model = "b" }).background(back), dark: false)
    }
}
