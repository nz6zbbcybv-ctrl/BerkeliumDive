import AppKit
import Carbon.HIToolbox
import SwiftUI

extension Notification.Name { static let berkeliumShown = Notification.Name("berkeliumShown") }

@_silgen_name("sandbox_init_with_parameters")
private func sandboxInit(_ profile: UnsafePointer<CChar>, _ flags: UInt64, _ parameters: UnsafePointer<UnsafePointer<CChar>?>?, _ error: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>?) -> Int32

/// The same lock the worker uses (crates/lock). It covers this window too.
private func lockNetwork() -> Bool {
    sandboxInit("(version 1)(allow default)(deny network*)(deny mach-lookup (global-name \"com.apple.nsurlsessiond\")(global-name \"com.apple.dnssd.service\"))", 0, nil, nil) == 0
}

/// Floats above other apps and accepts typing without becoming the active app,
/// so the app you were using stays in front, ready to be worked in.
final class FloatingPanel: NSPanel {
    var onEscape: () -> Void = {}
    override var canBecomeKey: Bool { true }
    override func cancelOperation(_ sender: Any?) { onEscape() }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private let engine = Engine()
    private var panel: FloatingPanel!
    private var item: NSStatusItem!
    private var hotKey: EventHotKeyRef?
    private var size: NSKeyValueObservation?
    private var pressed = false, tapHides = false
    private var windows: [String: NSWindow] = [:]
    private var dragEnd: Any?
    private let pointer = Pointer()

    func applicationDidFinishLaunching(_ note: Notification) {
        Engine.dropDeadPermission()
        do {
            // The worker locks itself before doing anything else, and so does this
            // app below. The Fish Audio voice, online models and tools, if they were
            // turned on, are the only helpers that may go online.
            try engine.launch(helper: Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/berkelium"))
            engine.launchFish(helper: Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/berkelium-voice"))
            engine.launchCloud(helper: Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/berkelium-cloud"))
            engine.box.launch(Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/berkelium-tools"))
            guard lockNetwork() else { throw CocoaError(.featureUnsupported) }
        } catch {
            let alert = NSAlert()
            alert.messageText = "Berkelium Dive can’t start safely"
            alert.informativeText = "It could not cut itself off from the internet, so it won’t run."
            alert.runModal()
            return NSApp.terminate(nil)
        }
        _ = registerShortcut()
        rescale(NSScreen.main)
        buildPanel()
        buildMenu()
        dragEnd = NSEvent.addLocalMonitorForEvents(matching: .leftMouseUp) { [weak self] event in
            DispatchQueue.main.async { self?.dropped() }
            return event
        }
        engine.point = { [weak self] at in
            guard let self else { return }
            self.pointer.pace = Double(self.engine.pace) / 1000
            self.pointer.go(to: at)
        }
        engine.reveal = { [weak self] in self?.show(takeKeyboard: false) }
        engine.hide = { [weak self] in self?.panel.orderOut(nil) }
        engine.resized = { [weak self] in self?.rescale(self?.panel.screen) }
        engine.openSettings = { [weak self] in self?.openSettings() }
        engine.openSetup = { [weak self] in self?.openSetup() }
        engine.send("status")
        // For opening at login without getting in the way.
        if !CommandLine.arguments.contains("--background") { show(takeKeyboard: true) }
    }

    private func buildPanel() {
        panel = FloatingPanel(contentRect: NSRect(x: 0, y: 0, width: Panel.width, height: 66), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        panel.level = .floating
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false // The glass casts its own.
        panel.isMovableByWindowBackground = true
        panel.hidesOnDeactivate = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.title = "Berkelium Dive"
        panel.onEscape = { [weak self] in self?.escape() }
        let host = NSHostingController(rootView: Panel(engine: engine))
        host.sizingOptions = [.preferredContentSize]
        panel.contentViewController = host
        // Grow downward, keeping the top edge still.
        size = host.observe(\.preferredContentSize, options: [.new]) { [weak self] _, change in
            MainActor.assumeIsolated {
                guard let self, let new = change.newValue, new.height > 0 else { return }
                let old = self.panel.frame
                self.panel.setFrame(NSRect(x: old.minX, y: old.maxY - new.height, width: new.width, height: new.height), display: true)
                if new.width != old.width { self.park(on: self.panel.screen ?? NSScreen.main) }
            }
        }
    }

    private func show(takeKeyboard: Bool) {
        if !panel.isVisible {
            rescale(NSScreen.main)
            park(on: NSScreen.main)
        }
        if takeKeyboard {
            engine.send("status")
            engine.warm()
            panel.makeKeyAndOrderFront(nil)
            NotificationCenter.default.post(name: .berkeliumShown, object: nil)
        } else if engine.question != nil || !engine.message.isEmpty || panel.isVisible {
            panel.orderFrontRegardless()
        }
    }

    /// A screen with small points, such as a 4K display without scaling, gets a
    /// larger Berkelium Dive, so it is the same size to the eye everywhere.
    private func rescale(_ screen: NSScreen?) {
        var fit: CGFloat = 1
        if let id = screen?.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID, let wide = screen?.frame.width {
            let inches = CGDisplayScreenSize(id).width / 25.4
            // Laptops sit closer to the eye than the screens this is meant for.
            if inches > 0, CGDisplayIsBuiltin(id) == 0 { fit = min(1.8, max(1, wide / inches / 110)) }
        }
        let scale = (fit * engine.size * 20).rounded() / 20
        guard scale != engine.scale else { return }
        Look.scale = scale
        engine.scale = scale
    }

    /// Under the menu bar: the middle, or either corner. A menu bar that hides
    /// itself still gets its space, so it never slides over Berkelium Dive.
    private func spot(_ side: HorizontalAlignment, on screen: NSScreen) -> NSPoint {
        let area = screen.visibleFrame, whole = screen.frame, w = panel.frame.width
        let top = min(area.maxY, whole.maxY - NSStatusBar.system.thickness - 2)
        return NSPoint(x: side == .leading ? area.minX : side == .trailing ? area.maxX - w : whole.midX - w / 2, y: top)
    }
    private func park(on screen: NSScreen?) {
        if let screen { panel.setFrameTopLeftPoint(spot(engine.side, on: screen)) }
    }

    /// Dragging ends at the nearest of the three places.
    private func dropped() {
        guard panel.isVisible, let screen = panel.screen else { return }
        let home = spot(engine.side, on: screen)
        guard abs(panel.frame.minX - home.x) > 1 || abs(panel.frame.maxY - home.y) > 1 else { return }
        let third = (panel.frame.midX - screen.frame.minX) / screen.frame.width
        engine.side = third < 0.33 ? .leading : third > 0.67 ? .trailing : .center
        rescale(screen)
        park(on: screen)
    }

    // MARK: Windows

    private func openSettings() { open("Settings") { Settings(engine: self.engine) } }
    private func openSetup() {
        open("Set up Berkelium Dive") { Setup(engine: self.engine) { [weak self] in
            self?.windows["Set up Berkelium Dive"]?.close()
            self?.show(takeKeyboard: true)
        } }
    }
    /// Built when opened and thrown away when closed, so they cost nothing.
    private func open<V: View>(_ title: String, _ view: () -> V) {
        engine.send("status")
        if windows[title] == nil {
            let w = NSWindow(contentViewController: NSHostingController(rootView: view()))
            w.title = title
            w.styleMask = [.titled, .closable, .fullSizeContentView]
            if title != "Settings" { w.titlebarAppearsTransparent = true; w.titleVisibility = .hidden }
            w.isReleasedWhenClosed = false
            w.center()
            windows[title] = w
            NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: w, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { _ = self?.windows.removeValue(forKey: title) }
            }
        }
        NSApp.activate(ignoringOtherApps: true)
        windows[title]?.makeKeyAndOrderFront(nil)
    }

    private func escape() {
        if engine.question != nil { engine.answer(false) }
        else if engine.mode == .working { engine.stop() }
        else if engine.mode == .listening { engine.cancelListening() }
        else if !engine.message.isEmpty { engine.dismiss() }
        else { panel.orderOut(nil) }
    }

    // MARK: Menu bar

    private func buildMenu() {
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        let icon = NSImage(size: NSSize(width: 18, height: 18), flipped: false) { _ in
            NSColor.black.set()
            NSBezierPath(ovalIn: NSRect(x: 4, y: 3, width: 10, height: 10)).fill()
            let arc = NSBezierPath()
            arc.appendArc(withCenter: NSPoint(x: 9, y: 8), radius: 7.4, startAngle: 126, endAngle: 20, clockwise: true)
            arc.lineWidth = 1.2
            arc.stroke()
            NSBezierPath(ovalIn: NSRect(x: 3.1, y: 12.4, width: 3.2, height: 3.2)).fill()
            return true
        }
        icon.isTemplate = true
        item.button?.image = icon
        item.button?.setAccessibilityLabel("Berkelium Dive")
        item.button?.target = self
        item.button?.action = #selector(clicked)
        item.button?.sendAction(on: [.leftMouseUp, .rightMouseUp])

        // Borderless apps still need an Edit menu for copy and paste to work.
        let edit = NSMenu(title: "Edit")
        for (title, action, key) in [("Undo", "undo:", "z"), ("Cut", "cut:", "x"), ("Copy", "copy:", "c"), ("Paste", "paste:", "v"), ("Select All", "selectAll:", "a")] {
            edit.addItem(withTitle: title, action: Selector(action), keyEquivalent: key)
        }
        edit.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        let main = NSMenu()
        for menu in [ownMenu(), edit] {
            let holder = NSMenuItem()
            main.addItem(holder)
            main.setSubmenu(menu, for: holder)
        }
        NSApp.mainMenu = main
    }
    private func ownMenu() -> NSMenu {
        let menu = NSMenu()
        for (title, action, key) in [("Talk or type", #selector(swapInput), "d"), ("Settings…", #selector(settings), ","), ("Quit Berkelium Dive", #selector(quit), "q")] {
            menu.addItem(withTitle: title, action: action, keyEquivalent: key).target = self
        }
        return menu
    }
    @objc private func swapInput() { show(takeKeyboard: true); engine.swap() }
    @objc private func settings() { openSettings() }
    @objc private func quit() { NSApp.terminate(nil) }
    @objc private func clicked() {
        guard NSApp.currentEvent?.type == .rightMouseUp, let button = item.button else { return toggle() }
        ownMenu().popUp(positioning: nil, at: NSPoint(x: 0, y: button.bounds.maxY + 4), in: button)
    }
    private func toggle() { panel.isVisible ? panel.orderOut(nil) : show(takeKeyboard: true) }

    // MARK: Shortcut

    /// Press shows the window. Holding it listens, and letting go starts the task.
    private func registerShortcut() -> Bool {
        var kinds = [EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed)),
                     EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyReleased))]
        InstallEventHandler(GetApplicationEventTarget(), { _, event, me in
            guard let event, let me else { return noErr }
            let down = GetEventKind(event) == UInt32(kEventHotKeyPressed)
            MainActor.assumeIsolated { Unmanaged<AppDelegate>.fromOpaque(me).takeUnretainedValue().shortcut(down) }
            return noErr
        }, 2, &kinds, Unmanaged.passUnretained(self).toOpaque(), nil)
        return RegisterEventHotKey(UInt32(kVK_Space), UInt32(controlKey | optionKey), EventHotKeyID(signature: 0x486f6d65, id: 1), GetApplicationEventTarget(), 0, &hotKey) == noErr
    }

    private func shortcut(_ down: Bool) {
        pressed = down
        guard down else {
            if engine.mode == .listening { engine.endListening() } else if tapHides { panel.orderOut(nil) }
            tapHides = false
            return
        }
        // Tapping again puts Berkelium Dive away.
        tapHides = panel.isVisible && panel.isKeyWindow && engine.mode == .idle
        show(takeKeyboard: true)
        // A quick tap is for typing. The microphone turns on only for a hold.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.18) {
            if self.pressed { self.tapHides = false; self.engine.beginListening() }
        }
    }
}

#if !SNAPSHOT
@main
enum Main {
    @MainActor static func main() {
        let delegate = AppDelegate()
        NSApplication.shared.delegate = delegate
        NSApplication.shared.setActivationPolicy(.accessory)
        withExtendedLifetime(delegate) { NSApplication.shared.run() }
    }
}
#endif
