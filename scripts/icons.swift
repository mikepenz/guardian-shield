// Makes every picture from the drawings after a change: swift scripts/icons.swift
// Drawings: app/src-tauri/icons/AppIcon.icon, edited with Icon Composer, and the tray-*.svg files next to it.
// The app itself gets its icon from bundle.sh, which compiles AppIcon.icon. macOS draws all looks and sizes from that.
import AppKit

let icons = URL(fileURLWithPath: "app/src-tauri/icons"), exports = URL(fileURLWithPath: "design/icons")
let temporary = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
try! FileManager.default.createDirectory(at: exports, withIntermediateDirectories: true)
try! FileManager.default.createDirectory(at: temporary.appendingPathComponent("icon.iconset"), withIntermediateDirectories: true)

func run(_ tool: String, _ arguments: [String]) {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: tool)
    p.arguments = arguments
    p.standardOutput = FileHandle.nullDevice
    try! p.run()
    p.waitUntilExit()
    precondition(p.terminationStatus == 0, "\(tool) failed")
}

func picture(_ size: Int, _ file: URL, _ draw: (CGFloat) -> Void) {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
                               isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    draw(CGFloat(size))
    NSGraphicsContext.restoreGraphicsState()
    try! rep.representation(using: .png, properties: [:])!.write(to: file)
}

/// One look of the app icon, filling the whole picture.
func render(_ look: String, _ size: Int, _ file: URL) {
    run("/Applications/Xcode.app/Contents/Applications/Icon Composer.app/Contents/Executables/ictool",
        [icons.appendingPathComponent("AppIcon.icon").path, "--export-image", "--output-file", file.path, "--platform", "macOS",
         "--rendition", look, "--width", "\(size)", "--height", "\(size)", "--scale", "1", "--design-generation", "27"])
}

// The menu bar shows 22 points, so twice that many pixels keep the edges sharp. The drawing takes 18 of them.
for state in ["ok", "waiting", "paused", "off"] {
    let drawing = NSImage(contentsOf: icons.appendingPathComponent("tray-\(state).svg"))!
    picture(44, icons.appendingPathComponent("tray-\(state).png")) { size in
        drawing.draw(in: NSRect(x: 4, y: 4, width: size - 8, height: size - 8))
    }
}

// The six looks of macOS, for the website, documentation and stores.
let looks = [("Default", "light"), ("Dark", "dark"), ("ClearLight", "clear-light"), ("ClearDark", "clear-dark"), ("TintedLight", "tinted-light"), ("TintedDark", "tinted-dark")]
DispatchQueue.concurrentPerform(iterations: looks.count) { i in
    render(looks[i].0, 1024, exports.appendingPathComponent("app-icon-\(looks[i].1).png"))
}

// One file with the classic sizes, for disk images and tools that do not know layers. There the shape sits in a margin and has a shadow.
let sizes = [16, 32, 64, 128, 256, 512, 1024]
DispatchQueue.concurrentPerform(iterations: sizes.count) { i in
    render("Default", Int((Double(sizes[i]) * 824 / 1024).rounded()), temporary.appendingPathComponent("\(sizes[i]).png"))
}
func classic(_ size: Int, _ file: URL) {
    let image = NSImage(contentsOf: temporary.appendingPathComponent("\(size).png"))!
    picture(size, file) { full in
        let shape = (full * 824 / 1024).rounded(), edge = ((full - shape) / 2).rounded(.down)
        let shadow = NSShadow()
        shadow.shadowColor = NSColor.black.withAlphaComponent(0.3)
        shadow.shadowOffset = NSSize(width: 0, height: -full * 10 / 1024)
        shadow.shadowBlurRadius = full * 20 / 1024
        shadow.set()
        image.draw(in: NSRect(x: edge, y: full - shape - edge, width: shape, height: shape))
    }
}
for points in [16, 32, 128, 256, 512] {
    classic(points, temporary.appendingPathComponent("icon.iconset/icon_\(points)x\(points).png"))
    classic(points * 2, temporary.appendingPathComponent("icon.iconset/icon_\(points)x\(points)@2x.png"))
}
run("/usr/bin/iconutil", ["-c", "icns", temporary.appendingPathComponent("icon.iconset").path, "-o", exports.appendingPathComponent("GuardianShield.icns").path])
classic(1024, icons.appendingPathComponent("icon.png")) // For Tauri, which wants one picture.
try! FileManager.default.removeItem(at: temporary)
