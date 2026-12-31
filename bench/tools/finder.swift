// Helper for bench/run.py. Touches only Finder windows that show a folder
// inside the temporary directory given first; yours are left alone.
//   finder TEMPDIR list          print matching windows
//   finder TEMPDIR close         close them
//   finder TEMPDIR front         succeed only if the front one is ours
//   finder TEMPDIR view NAME     set the front one to "list view" or "icon view"
import AppKit
let a = CommandLine.arguments
guard a.count > 2, let finder = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.finder").first else { exit(2) }
func get(_ e: AXUIElement, _ n: String) -> AnyObject? { var o: AnyObject?; AXUIElementCopyAttributeValue(e, n as CFString, &o); return o }
func find(_ e: AXUIElement, _ depth: Int, _ test: (AXUIElement) -> Bool) -> AXUIElement? {
    if test(e) { return e }
    if depth == 0 { return nil }
    for c in get(e, "AXChildren") as? [AXUIElement] ?? [] { if let r = find(c, depth - 1, test) { return r } }
    return nil
}
/// The folder a window shows, from its path bar. Finder gives it nowhere else.
func folder(_ w: AXUIElement) -> [String] {
    guard let bar = find(w, 5, { (get($0, "AXRole") as? String) == "AXList" && (get($0, "AXDescription") as? String) == "path" }) else { return [] }
    var out: [String] = []
    func read(_ e: AXUIElement) {
        if (get(e, "AXRole") as? String) == "AXStaticText" { out.append(get(e, "AXValue") as? String ?? "") }
        (get(e, "AXChildren") as? [AXUIElement] ?? []).forEach(read)
    }
    read(bar)
    return Array(out.dropFirst()) // The disk's name.
}
func plain(_ p: String) -> String { p.hasPrefix("/private") ? String(p.dropFirst(8)) : p }
let root = plain(URL(fileURLWithPath: a[1]).path)
let all = get(AXUIElementCreateApplication(finder.processIdentifier), "AXWindows") as? [AXUIElement] ?? []
let mine = all.filter { w in
    let parts = folder(w)
    guard root.count > 10, plain("/" + parts.joined(separator: "/")).hasPrefix(root + "/"), let i = parts.firstIndex(of: "T"), i + 1 < parts.count else { return false }
    return parts[i + 1].hasPrefix("berkelium-bench-") || parts[i + 1].hasPrefix("tmp.")
}
switch a[2] {
case "list":
    print("\(mine.count) of \(all.count) windows")
    mine.forEach { print(get($0, "AXTitle") as? String ?? "") }
case "front":
    guard let f = get(AXUIElementCreateApplication(finder.processIdentifier), "AXFocusedWindow") else { exit(1) }
    exit(mine.contains { CFEqual($0, f) } ? 0 : 1)
case "close":
    for w in mine { if let b = get(w, "AXCloseButton") { AXUIElementPerformAction(b as! AXUIElement, "AXPress" as CFString); usleep(60_000) } }
case "view":
    guard let w = mine.first, let b = find(w, 9, { (get($0, "AXRole") as? String) == "AXRadioButton" && (get($0, "AXDescription") as? String) == a[3] }) else { exit(1) }
    AXUIElementPerformAction(b, "AXPress" as CFString)
default: exit(2)
}
