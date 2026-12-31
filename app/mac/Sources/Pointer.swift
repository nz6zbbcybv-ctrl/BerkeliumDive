import AppKit
import SwiftUI

/// Berkelium Dive's own pointer. It shows where the next action lands and never
/// moves yours. The layer exists only while a task is running, ignores every
/// click, and is moved by the system compositor.
@MainActor
final class Pointer {
    private var panel: NSPanel?
    /// How long it takes to arrive, in seconds.
    var pace = 0.12
    private let arrow = CALayer(), ring = CAShapeLayer()

    /// `target` is measured from the top left of the main screen. nil hides it.
    func go(to target: CGRect?) {
        guard let target, let main = NSScreen.screens.first else {
            panel?.orderOut(nil)
            panel = nil
            return
        }
        let box = CGRect(x: target.minX, y: main.frame.height - target.maxY, width: target.width, height: target.height)
        let spot = CGPoint(x: box.midX, y: box.midY)
        guard let screen = NSScreen.screens.first(where: { $0.frame.contains(spot) }) else { return }
        let fresh = panel == nil || panel?.frame != screen.frame
        if fresh { open(on: screen) }
        let here = CGPoint(x: spot.x - screen.frame.minX, y: spot.y - screen.frame.minY)
        let start = fresh ? CGPoint(x: screen.frame.width / 2, y: screen.frame.height - 40) : (arrow.presentation() ?? arrow).position
        let still = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion

        CATransaction.begin()
        CATransaction.setDisableActions(true)
        arrow.position = here
        // Large areas get a mark at the point of action, not an outline.
        let mark = box.width > 700 || box.height > 300 ? CGRect(x: here.x - 16, y: here.y - 16, width: 32, height: 32)
            : box.offsetBy(dx: -screen.frame.minX, dy: -screen.frame.minY).insetBy(dx: -4, dy: -4)
        ring.path = CGPath(roundedRect: mark, cornerWidth: min(9, mark.height / 2), cornerHeight: min(9, mark.height / 2), transform: nil)
        CATransaction.commit()

        if !still {
            let move = CABasicAnimation(keyPath: "position")
            move.fromValue = start
            move.toValue = here
            move.duration = max(0.08, pace)
            move.timingFunction = CAMediaTimingFunction(controlPoints: 0.2, 0.8, 0.2, 1)
            arrow.add(move, forKey: "move")
        }
        let flash = CAKeyframeAnimation(keyPath: "opacity")
        flash.values = [0, 0, 1, 1, 0]
        flash.keyTimes = [0, 0.2, 0.3, 0.6, 1]
        flash.duration = 1
        ring.add(flash, forKey: "flash")
    }

    private func open(on screen: NSScreen) {
        panel?.orderOut(nil)
        let p = NSPanel(contentRect: screen.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        p.level = .statusBar
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = false
        p.ignoresMouseEvents = true
        p.hidesOnDeactivate = false
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        p.setAccessibilityElement(false)
        let view = NSView(frame: CGRect(origin: .zero, size: screen.frame.size))
        view.wantsLayer = true
        p.contentView = view

        // Black with a white edge, like a system pointer, on a 22 point square.
        let box = CGRect(x: 0, y: 0, width: 22, height: 22), shape = CAShapeLayer(), edge = CAShapeLayer()
        for l in [edge, shape] {
            l.path = Arrow.path(in: box.insetBy(dx: 2.5, dy: 2.5))
            l.lineJoin = .round
            l.fillColor = .black
        }
        edge.strokeColor = .white
        edge.lineWidth = 4.5
        shape.strokeColor = .black
        shape.lineWidth = 1.5
        arrow.transform = CATransform3DMakeScale(Look.scale, Look.scale, 1)
        arrow.sublayers = nil
        arrow.bounds = box
        arrow.anchorPoint = CGPoint(x: 0.09, y: 0.91)
        arrow.shadowOpacity = 0.35
        arrow.shadowRadius = 4
        arrow.shadowOffset = CGSize(width: 0, height: -2)
        arrow.addSublayer(edge)
        arrow.addSublayer(shape)
        ring.fillColor = NSColor(Look.azure).withAlphaComponent(0.1).cgColor
        ring.strokeColor = NSColor(Look.azure).cgColor
        ring.lineWidth = 2
        ring.opacity = 0
        view.layer?.addSublayer(ring)
        view.layer?.addSublayer(arrow)
        p.orderFrontRegardless()
        panel = p
    }
}
