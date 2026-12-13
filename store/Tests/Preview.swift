import AppKit
import SwiftUI

@main
enum Preview {
    @MainActor static func main() throws {
        _ = NSApplication.shared
        NSApp.appearance = NSAppearance(named: .aqua)
        let model = Model()
        let root = URL(fileURLWithPath: "/Studio")
        let samples = [("Video Projects", 23480), ("Photography", 15820), ("Design Assets", 8900),
                       ("Recordings", 7150), ("Archive.zip", 4300), ("Documents", 2800),
                       ("Illustrations", 1600), ("Fonts", 890), ("Notes", 640), ("Drafts", 370)]
        let entries = samples.map { name, mb in
            Entry(url: root.appendingPathComponent(name), size: Int64(mb) * 1000000,
                  files: name.hasSuffix("zip") ? 1 : mb / 6, skipped: 0,
                  children: name.hasSuffix("zip") ? nil : [])
        }
        model.path = [Entry(url: root, size: entries.map(\.size).reduce(0,+),
                            files: entries.map(\.files).reduce(0,+), skipped: 0, children: entries)]
        let size = NSSize(width: 1280, height: 800)
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless],
                              backing: .buffered, defer: false)
        let view = NSHostingView(rootView: Browser(model: model).frame(width: size.width, height: size.height)
            .background(Color(nsColor: .windowBackgroundColor)))
        window.contentView = view
        view.layoutSubtreeIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.4))
        guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { fatalError() }
        view.cacheDisplay(in: view.bounds, to: rep)
        try rep.representation(using: .jpeg, properties: [.compressionFactor: 0.98])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
    }
}
