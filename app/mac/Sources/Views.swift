import SwiftUI

/// Apple's own type and glass, in light or dark, with one lit accent.
/// Everything is measured in `pt`, which follows the screen's real density.
enum Look {
    static let azure = Color(hex: 0x4fa8ff), sky = Color(hex: 0x3fd0ff), deep = Color(hex: 0x1f5cff), ink = Color(hex: 0x061230)
    @MainActor static var scale: CGFloat = 1
    @MainActor static func font(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font { .system(size: pt(size), weight: weight) }
}
@MainActor func pt(_ v: CGFloat) -> CGFloat { v * Look.scale }

extension Color {
    init(hex: UInt32) { self.init(.sRGB, red: Double(hex >> 16 & 255) / 255, green: Double(hex >> 8 & 255) / 255, blue: Double(hex & 255) / 255) }
}

/// Real glass on macOS 26 and later, a blurred material before that.
struct Glass: ViewModifier {
    let radius: CGFloat
    static var plain = false // For drawing pictures of the window, where nothing is behind it.
    @Environment(\.colorScheme) private var scheme
    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: pt(radius), style: radius > 20 ? .continuous : .circular)
        if Glass.plain {
            content.background(shape.fill(scheme == .dark ? Color(hex: 0x18191c).opacity(0.86) : Color(hex: 0xf7f7f8).opacity(0.88)).shadow(color: .black.opacity(0.22), radius: 8, y: 3))
                .overlay(shape.strokeBorder(.white.opacity(scheme == .dark ? 0.12 : 0.6), lineWidth: 0.75))
        } else if #available(macOS 26, *) {
            content.glassEffect(.regular, in: shape)
        } else {
            content.background(shape.fill(.regularMaterial).shadow(color: .black.opacity(0.22), radius: 8, y: 3))
                .overlay(shape.strokeBorder(.white.opacity(0.2), lineWidth: 0.75))
        }
    }
}
extension View { func glass(_ radius: CGFloat) -> some View { modifier(Glass(radius: radius)) } }

/// The light with a pointer in it: blue at heart, white hot at the edge, and
/// never quite round. Only the light turns, and the system compositor turns it.
struct Orb: NSViewRepresentable {
    let size: CGFloat, seconds: Double

    final class Light: NSView {
        let body = CALayer()
        var seconds = -1.0
        init(_ d: CGFloat) {
            super.init(frame: NSRect(x: 0, y: 0, width: d, height: d))
            wantsLayer = true
            layer?.masksToBounds = false
            let box = CGRect(x: 0, y: 0, width: d, height: d), edge = Light.edge(in: box)
            func glow(_ at: CGPoint, _ radius: CGFloat, _ stops: [(Color, CGFloat, NSNumber)]) -> CAGradientLayer {
                let g = CAGradientLayer()
                g.type = .radial
                g.frame = CGRect(x: at.x - radius, y: at.y - radius, width: radius * 2, height: radius * 2)
                g.startPoint = CGPoint(x: 0.5, y: 0.5)
                g.endPoint = CGPoint(x: 1, y: 1)
                g.colors = stops.map { NSColor($0.0).withAlphaComponent($0.1).cgColor }
                g.locations = stops.map(\.2)
                return g
            }
            body.frame = box
            let fill = CALayer(), mask = CAShapeLayer()
            fill.frame = box
            mask.path = edge
            fill.mask = mask
            fill.backgroundColor = NSColor(Look.sky).cgColor
            fill.addSublayer(glow(CGPoint(x: d * 0.62, y: d * 0.24), d * 0.62, [(Look.deep, 1, 0), (Look.deep, 0.75, 0.45), (Look.deep, 0, 1)]))
            fill.addSublayer(glow(CGPoint(x: d * 0.66, y: d * 0.74), d * 0.42, [(Color(hex: 0x4ff0ff), 0.9, 0), (Color(hex: 0x4ff0ff), 0, 1)]))
            // The hot edge: a wide soft stroke, then a fine bright one.
            for (width, alpha, blur) in [(0.2, 0.42, true), (0.11, 0.6, true), (0.035, 0.95, false)] {
                let rim = CAShapeLayer()
                rim.path = edge
                rim.fillColor = nil
                rim.strokeColor = NSColor.white.withAlphaComponent(alpha).cgColor
                rim.lineWidth = d * width
                if blur { rim.shadowColor = .white; rim.shadowOpacity = 0.9; rim.shadowRadius = d * 0.05; rim.shadowOffset = .zero }
                fill.addSublayer(rim)
            }
            body.addSublayer(fill)
            layer?.addSublayer(body)
            let arrow = CAShapeLayer()
            arrow.path = Arrow.path(in: CGRect(x: d * 0.35, y: d * 0.31, width: d * 0.36, height: d * 0.36))
            arrow.fillColor = NSColor(Look.ink).cgColor
            arrow.strokeColor = arrow.fillColor
            arrow.lineWidth = d * 0.1
            arrow.lineJoin = .round
            layer?.addSublayer(arrow)
        }
        required init?(coder: NSCoder) { nil }

        /// A circle that swells three times on its way round, like a pebble.
        static func edge(in r: CGRect) -> CGPath {
            let p = CGMutablePath(), most = r.width / 2
            for n in 0..<120 {
                let a = CGFloat(n) / 120 * 2 * .pi, d = most * (0.97 + 0.03 * cos(3 * a))
                let at = CGPoint(x: r.midX + d * cos(a), y: r.midY + d * sin(a))
                n == 0 ? p.move(to: at) : p.addLine(to: at)
            }
            p.closeSubpath()
            return p
        }
        func turn(_ s: Double) {
            guard s != seconds else { return }
            seconds = s
            body.removeAllAnimations()
            guard s > 0 else { return }
            let a = CABasicAnimation(keyPath: "transform.rotation.z")
            a.byValue = -2 * Double.pi
            a.duration = s
            a.repeatCount = .infinity
            a.isRemovedOnCompletion = false
            body.add(a, forKey: "turn")
        }
    }
    func makeNSView(context: Context) -> Light { Light(size) }
    func updateNSView(_ view: Light, context: Context) { view.turn(seconds) }
}

/// A plain pointer, tip at the top left.
enum Arrow {
    static func path(in r: CGRect) -> CGPath {
        let p = CGMutablePath()
        func at(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: r.minX + x * r.width, y: r.minY + y * r.height) }
        p.move(to: at(0, 1))
        p.addLine(to: at(0.34, 0.02))
        p.addLine(to: at(0.53, 0.47))
        p.addLine(to: at(0.98, 0.66))
        p.closeSubpath()
        return p
    }
}

struct RoundButton: View {
    enum Style { case plain, solid, small }
    let symbol: String, label: String
    var style = Style.plain
    let action: () -> Void
    @State private var hover = false
    @Environment(\.colorScheme) private var scheme
    var body: some View {
        let d: CGFloat = style == .small ? 17 : 24
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: pt(style == .plain ? 14 : style == .solid ? 10 : 8), weight: style == .plain ? .regular : .bold))
                .foregroundStyle(style == .solid ? (scheme == .dark ? Color.black : .white) : .primary)
                .frame(width: pt(d), height: pt(d))
                .background { if style == .solid { Circle().fill(.primary) } else if hover && style == .plain { Circle().fill(.primary.opacity(0.1)) } }
                .contentShape(Circle())
        }.buttonStyle(.plain).onHover { hover = $0 }.accessibilityLabel(label).help(label)
    }
}

/// Two equal buttons under a question. The main one is solid.
struct Choice: ButtonStyle {
    var main = false
    @State private var hover = false
    @Environment(\.colorScheme) private var scheme
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(Look.font(12.5, .medium)).lineLimit(1)
            .foregroundStyle(main ? AnyShapeStyle(scheme == .dark ? Color.black : .white) : AnyShapeStyle(.primary))
            .frame(maxWidth: .infinity).frame(height: pt(30))
            .background(main ? AnyShapeStyle(.primary) : AnyShapeStyle(.primary.opacity(hover ? 0.16 : 0.09)), in: Capsule())
            .opacity(configuration.isPressed ? 0.7 : main && hover ? 0.88 : 1)
            .contentShape(Capsule())
            .onHover { hover = $0 }
    }
}

/// What floats at the top of the screen: one bar, to type in, to talk to, and to
/// watch. A question takes its place until it is answered.
struct Panel: View {
    @ObservedObject var engine: Engine
    @MainActor static var width: CGFloat { pt(400) }
    @FocusState private var typing: Bool
    @State private var hover = false
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        VStack(alignment: engine.side, spacing: pt(8)) {
            if let q = engine.question {
                Asking(engine: engine, question: q).id(q.text)
            } else {
                Group { if engine.talking { voice } else { field } }
                    .overlay(alignment: .topLeading) {
                        if hover { RoundButton(symbol: "xmark", label: "Hide", style: .small) { engine.hide() }.glass(9).offset(x: pt(-6), y: pt(-6)) }
                    }
                    .onHover { hover = $0 }
                    .contextMenu {
                        Button("Settings…") { engine.openSettings() }
                        Button("Quit Berkelium Dive") { NSApp.terminate(nil) }
                    }
                if engine.mode == .idle, !engine.message.isEmpty { Note(text: engine.message) { engine.dismiss() } }
            }
        }
        .padding(.horizontal, pt(16)).padding(.top, pt(8)).padding(.bottom, pt(18))
        .frame(width: Panel.width, alignment: Alignment(horizontal: engine.side, vertical: .top))
        .font(Look.font(13.5))
        .onAppear { typing = true }
        // The field can't take the keyboard while it is away.
        .onChange(of: engine.mode == .idle) { ready in if ready { DispatchQueue.main.async { typing = true } } }
        .onReceive(NotificationCenter.default.publisher(for: .berkeliumShown)) { _ in typing = true }
        .id(engine.scale)
    }

    // MARK: Typing

    private var working: Bool { engine.mode == .working }
    private var wide: Bool { working || !engine.goal.isEmpty }

    private var field: some View {
        HStack(alignment: .center, spacing: pt(10)) {
            Orb(size: pt(24), seconds: still ? 0 : working ? 1.8 : 0).frame(width: pt(24), height: pt(24)).accessibilityHidden(true)
            if working {
                VStack(alignment: .leading, spacing: pt(1)) {
                    Text(engine.now ?? "").font(Look.font(13.5, .medium)).lineLimit(1)
                        .id(engine.now).transition(still ? .identity : .opacity)
                        .accessibilityAddTraits(.updatesFrequently)
                    Text(engine.goal).font(Look.font(11)).foregroundStyle(.secondary).lineLimit(1).truncationMode(.tail)
                }.frame(maxWidth: .infinity, alignment: .leading).animation(.easeOut(duration: 0.16), value: engine.now)
                RoundButton(symbol: "stop.fill", label: "Stop", style: .solid) { engine.stop() }.disabled(engine.stopping)
            } else {
                TextField("", text: $engine.goal, prompt: Text(engine.access == .chat ? "Ask me anything" : "What should I do?"), axis: .vertical)
                    .textFieldStyle(.plain).lineLimit(1...6).focused($typing).padding(.vertical, pt(4))
                    .onSubmit { engine.start() }
                    .onChange(of: engine.goal) { text in
                        // Return starts the task, even where a tall field would add a line.
                        if text.hasSuffix("\n") { engine.goal = String(text.dropLast()); engine.start(); return }
                        if text.count == 1 { engine.warm() }
                        engine.hint()
                    }
                    .accessibilityLabel("Ask Berkelium Dive")
                HStack(spacing: pt(4)) { if !wide || engine.remote != nil { ModelMenu(engine: engine) }; AccessMenu(engine: engine) }
                if wide {
                    RoundButton(symbol: "arrow.up", label: "Start", style: .solid) { engine.start() }
                } else {
                    RoundButton(symbol: "mic", label: "Talk") { engine.beginListening() }
                }
            }
        }
        .padding(.leading, pt(12)).padding(.trailing, pt(10)).padding(.vertical, pt(working ? 7 : 8))
        .frame(width: pt(wide ? 380 : 340))
        .glass(20)
        .animation(still ? nil : .spring(response: 0.3, dampingFraction: 0.88), value: wide)
    }

    // MARK: Talking

    private var voice: some View {
        VStack(spacing: pt(8)) {
            Orb(size: pt(64), seconds: still ? 0 : working ? 1.8 : 7)
                .frame(width: pt(64), height: pt(64))
                .shadow(color: Look.sky.opacity(0.4), radius: pt(9))
                .scaleEffect(1 + CGFloat(engine.mode == .listening ? engine.level * 0.16 : 0))
                .animation(.easeOut(duration: 0.12), value: engine.level)
                .accessibilityHidden(true)
            HStack(spacing: pt(10)) {
                Text(engine.now ?? (engine.goal.isEmpty ? "Listening" : engine.goal))
                    .font(Look.font(13.5, .medium)).lineLimit(1).truncationMode(working ? .tail : .head)
                RoundButton(symbol: "stop.fill", label: working ? "Stop" : "Done talking", style: .solid) { working ? engine.stop() : engine.endListening() }
                    .disabled(engine.stopping)
            }
            .padding(.leading, pt(16)).padding(.trailing, pt(6)).frame(height: pt(36)).frame(maxWidth: pt(360)).fixedSize(horizontal: true, vertical: false)
            .glass(18)
        }
        .padding(.top, pt(6))
    }
}

/// The one place that says how much it may do by itself.
struct AccessMenu: View {
    @ObservedObject var engine: Engine
    var body: some View {
        Menu {
            Picker("Mode", selection: $engine.access) {
                ForEach(Engine.Access.allCases) { a in Label { Text(a.name); Text(a.note) } icon: { Image(systemName: a.symbol) }.tag(a) }
            }.pickerStyle(.inline).labelsHidden()
        } label: {
            HStack(spacing: pt(3)) {
                Text(engine.access == .full ? "Full" : engine.access.name).font(Look.font(11.5, .medium))
                Image(systemName: "chevron.down").font(.system(size: pt(7), weight: .bold))
            }
            .foregroundStyle(engine.access == .full ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary))
            .padding(.horizontal, pt(8)).frame(height: pt(22)).background(.primary.opacity(0.07), in: Capsule()).contentShape(Capsule())
        }
        .menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden).fixedSize()
        .help(engine.access.note).accessibilityLabel("Mode: \(engine.access.name)")
    }
}

/// Which model thinks. A cloud means that what it is told leaves this Mac.
struct ModelMenu: View {
    @ObservedObject var engine: Engine
    var body: some View {
        Menu {
            ModelList(engine: engine)
            Divider()
            Button(engine.online ? "Online models…" : "Use an online model…") { engine.openSettings() }
        } label: {
            HStack(spacing: pt(3)) {
                Image(systemName: engine.remote == nil ? "cpu" : "cloud").font(.system(size: pt(11), weight: .medium))
                Image(systemName: "chevron.down").font(.system(size: pt(7), weight: .bold))
            }
            .foregroundStyle(.secondary)
            .padding(.horizontal, pt(7)).frame(height: pt(22)).background(.primary.opacity(0.07), in: Capsule()).contentShape(Capsule())
        }
        .menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden).fixedSize()
        .help(engine.remote.map { "\($0.name), online" } ?? "\(engine.modelName), on this Mac").accessibilityLabel("Model: \(engine.modelName)")
    }
}

/// Every model that can be picked now: first the ones here, then each company's.
struct ModelList: View {
    @ObservedObject var engine: Engine
    private var choice: Binding<String> {
        Binding(get: { engine.remote?.id ?? engine.model }, set: { id in
            if let r = engine.remotes.values.joined().first(where: { $0.id == id }) { engine.pick(r) } else if id != engine.remote?.id { engine.pick(path: id) }
        })
    }
    var body: some View {
        Section("On this Mac") {
            if engine.models.isEmpty { Text("None found") }
            Picker("On this Mac", selection: choice) {
                ForEach(engine.models) { Text("\($0.name)  (\($0.gigabytes, specifier: "%.0f") GB)\($0.path == engine.models.first?.path && engine.models.count > 1 ? ", recommended" : "")").tag($0.path) }
            }.pickerStyle(.inline).labelsHidden()
        }
        if engine.cloudOnline, !engine.keyed.isEmpty {
            Section("Online, with your key") {
                // Still loading its list, or no longer on it.
                if let now = engine.remote, !(engine.remotes[Company(rawValue: now.company) ?? .other] ?? []).contains(now) {
                    Picker("Now", selection: choice) { Text(now.name).tag(now.id) }.pickerStyle(.inline).labelsHidden()
                }
                ForEach(Company.allCases.filter { !(engine.remotes[$0] ?? []).isEmpty }) { c in
                    Menu(c.name) { company(c, engine.remotes[c] ?? []) }
                }
            }
        }
    }
    /// A very long list, such as OpenRouter's, is split up by who made each model.
    @ViewBuilder private func company(_ c: Company, _ all: [Remote]) -> some View {
        if all.count > 40 {
            let makers = Dictionary(grouping: all) { $0.model.split(separator: "/").first.map(String.init) ?? "" }
            ForEach(makers.keys.sorted(), id: \.self) { m in Menu(m) { picker(makers[m] ?? []) } }
        } else { picker(all) }
    }
    private func picker(_ all: [Remote]) -> some View {
        Picker("Model", selection: choice) { ForEach(all) { Text($0.name).tag($0.id) } }.pickerStyle(.inline).labelsHidden()
    }
}

/// What Berkelium Dive has to say when it is done.
struct Note: View {
    let text: String
    let close: () -> Void
    private var long: Bool { text.count > 42 }
    var body: some View {
        HStack(alignment: .top, spacing: pt(8)) {
            ScrollIfLong(max: pt(260)) { Text(text).multilineTextAlignment(.leading).lineSpacing(pt(3)).textSelection(.enabled) }.frame(maxWidth: long ? .infinity : nil, alignment: .leading)
            Button(action: close) { Image(systemName: "xmark").font(.system(size: pt(9), weight: .semibold)).foregroundStyle(.secondary).frame(width: pt(18), height: pt(18)).contentShape(Rectangle()) }
                .buttonStyle(.plain).accessibilityLabel("Dismiss")
        }
        .padding(.leading, pt(16)).padding(.trailing, pt(10)).padding(.vertical, pt(12))
        .frame(width: long ? pt(360) : nil, alignment: .leading)
        .glass(20)
    }
}

struct Asking: View {
    @ObservedObject var engine: Engine
    let question: Engine.Question
    @State private var detail = ""
    @FocusState private var typing: Bool

    var body: some View {
        let kind = question.kind
        VStack(spacing: 0) {
            Orb(size: pt(34), seconds: 0).frame(width: pt(34), height: pt(34)).accessibilityHidden(true)
            ScrollIfLong(max: pt(200)) {
                VStack(spacing: pt(8)) {
                    Text(title).font(Look.font(14, .medium)).multilineTextAlignment(.center).frame(maxWidth: .infinity)
                    if !details.isEmpty {
                        Text(details).font(Look.font(12)).lineSpacing(pt(3)).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                            .padding(pt(9)).background(.primary.opacity(0.07), in: RoundedRectangle(cornerRadius: pt(10), style: .continuous))
                    }
                }
            }.padding(.top, pt(10))
            if let more { Text(more).font(Look.font(12)).foregroundStyle(.secondary).multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true).padding(.top, pt(4)) }
            if kind == .detail {
                TextField("", text: $detail, prompt: Text("Type your answer")).textFieldStyle(.plain).focused($typing).onSubmit(reply)
                    .padding(.horizontal, pt(10)).frame(height: pt(28)).background(.primary.opacity(0.08), in: RoundedRectangle(cornerRadius: pt(9), style: .continuous))
                    .padding(.top, pt(10)).onAppear { typing = true }
            }
            HStack(spacing: pt(8)) {
                Button(labels.no) { engine.answer(false) }.buttonStyle(Choice())
                Button(labels.yes) { kind == .detail ? reply() : engine.answer(true) }.buttonStyle(Choice(main: true))
            }.padding(.top, pt(16))
        }
        .padding(pt(16)).frame(width: pt(300))
        .glass(24)
    }
    private func reply() {
        let text = detail.trimmingCharacters(in: .whitespacesAndNewlines)
        if !text.isEmpty { engine.answer(true, text: text) }
    }
    private var title: String {
        switch question.kind {
        case .approve: return question.text.split(separator: "\n", maxSplits: 1).first.map(String.init) ?? ""
        case .plan: return "Here’s the plan"
        case .detail: return question.text
        case .resume: return "Paused while you took over"
        }
    }
    /// What would be typed or replaced, under the question.
    private var details: String {
        if question.kind == .plan { return question.text }
        let parts = question.text.split(separator: "\n", maxSplits: 1)
        return question.kind == .approve && parts.count > 1 ? String(parts[1]) : ""
    }
    private var more: String? {
        switch question.kind {
        case .approve: return "Nothing happens unless you approve."
        case .plan: return "Nothing happens until you start it."
        case .detail: return nil
        case .resume: return "Shall I carry on?"
        }
    }
    private var labels: (no: String, yes: String) {
        switch question.kind {
        case .approve: return ("Dismiss", "Approve")
        case .plan: return ("Cancel", "Start")
        case .detail: return ("Cancel task", "Answer")
        case .resume: return ("Stop", "Carry on")
        }
    }
}

/// Takes only the height it needs, up to a limit.
struct ScrollIfLong<Content: View>: View {
    let max: CGFloat
    @ViewBuilder let content: Content
    var body: some View {
        ViewThatFits(in: .vertical) { content.fixedSize(horizontal: false, vertical: true); ScrollView { content } }.frame(maxHeight: max).fixedSize(horizontal: false, vertical: true)
    }
}
