import AppKit

/// A folder that looks different in light and in dark. Views that draw it need
/// not know; bitmaps made from it are for one of the two.
private final class FolderPicture: NSImage {
    /// Set once, before anyone else has seen the picture.
    nonisolated(unsafe) var pair: (day: NSImage, night: NSImage)?
}

extension NSImage {
    /// The picture as it is in one appearance.
    func settled(isDark: Bool) -> NSImage {
        guard let pair = (self as? FolderPicture)?.pair else { return self }
        return isDark ? pair.night : pair.day
    }
}

/// Folders in a theme's own colors, painted once and then only copied.
enum FolderArt {
    /// One picture for light and dark, sharp at every size the app uses.
    static func image(for theme: Theme, _ light: Theme.Colors, _ dark: Theme.Colors, isLocked: Bool) -> NSImage? {
        guard case .drawn(let draw) = theme.folders else {
            guard case .tinted = theme.folders, !isLocked else { return nil }
            return tinted(NSWorkspace.shared.icon(for: .folder), light, dark)
        }
        return pair(light, dark) { colors, pixels in
            bitmap(pixels) { square in
                draw(square, colors)
                if isLocked { drawLock(in: square) }
            }
        }
    }

    /// Any of the system's blue folders, with what is embossed on it, in the
    /// theme's `folder` color.
    static func tinted(_ icon: NSImage, _ light: Theme.Colors, _ dark: Theme.Colors) -> NSImage {
        pair(light, dark) { colors, pixels in
            let copy = bitmap(pixels) { icon.draw(in: $0) }
            tint(copy, with: colors.folder ?? colors.accent)
            return copy
        }
    }

    /// Icons are asked for between 20 and 200 points; these are twice that.
    private static let sizes = [40, 64, 128, 256, 512]

    private static func pair(
        _ light: Theme.Colors, _ dark: Theme.Colors, paint: (Theme.Colors, Int) -> NSBitmapImageRep
    ) -> NSImage {
        let (day, night) = (NSImage(size: size), NSImage(size: size))
        for pixels in sizes {
            day.addRepresentation(paint(light, pixels))
            night.addRepresentation(paint(dark, pixels))
        }
        let both = FolderPicture(size: size, flipped: false) { square in
            (Look.isDark(.currentDrawing()) ? night : day).draw(in: square)
            return true
        }
        both.pair = (day, night)
        return both
    }

    /// The same as the system's own icons.
    private static let size = NSSize(width: 32, height: 32)

    private static func bitmap(_ pixels: Int, _ draw: (NSRect) -> Void) -> NSBitmapImageRep {
        let bitmap = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: pixels * 4, bitsPerPixel: 32)!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        NSGraphicsContext.current?.imageInterpolation = .high
        draw(NSRect(x: 0, y: 0, width: pixels, height: pixels))
        NSGraphicsContext.restoreGraphicsState()
        return bitmap
    }

    /// Turns blues into shades of `shade`: dark stays dark and light stays
    /// light, so folds, edges and embossed symbols survive. Shadows, badges and
    /// anything else that is not blue is left alone.
    private static func tint(_ bitmap: NSBitmapImageRep, with shade: Shade) {
        guard let data = bitmap.bitmapData else { return }
        let target = [Float(shade.rgb >> 16 & 255), Float(shade.rgb >> 8 & 255), Float(shade.rgb & 255)].map { $0 / 255 }
        /// How bright the front of the system's folder is.
        let body: Float = 0.5
        for pixel in 0..<(bitmap.pixelsWide * bitmap.pixelsHigh) {
            let p = data + pixel * 4
            let alpha = Float(p[3]) / 255
            guard alpha > 0, Int(p[2]) > Int(p[0]) + 12 else { continue }
            let light = (0.299 * Float(p[0]) + 0.587 * Float(p[1]) + 0.114 * Float(p[2])) / 255 / alpha
            for channel in 0..<3 {
                let value = light <= body
                    ? target[channel] * light / body
                    : target[channel] + (1 - target[channel]) * (light - body) / (1 - body)
                p[channel] = UInt8(max(0, min(1, value * alpha)) * 255)
            }
        }
    }

    private static func drawLock(in square: NSRect) {
        let badge = NSRect(
            x: square.maxX - square.width * 0.34, y: square.minY + square.height * 0.08,
            width: square.width * 0.26, height: square.width * 0.26)
        NSColor.systemRed.setFill()
        NSBezierPath(ovalIn: badge).fill()
        NSColor.white.setFill()
        badge.insetBy(dx: badge.width * 0.24, dy: badge.height * 0.43).fill()
    }

    // MARK: Which folders

    /// The picture for a folder, given the one macOS has for it. Folders with
    /// an icon or a color of their own keep it. Off the main thread: it draws.
    static func picture(of path: String, system: NSImage, in look: Look) -> NSImage {
        guard let folder = look.folder, let light = look.theme.light, let dark = look.theme.dark else { return system }
        let (this, plain) = (thumbnail(system), plainThumbnail)
        if this == plain { return folder }
        // The upper part of an embossed or locked folder is still the plain one.
        guard zip(this, plain).prefix(6 * 16 * 4).allSatisfy({ abs(Int($0) - Int($1)) <= 4 }) else { return system }
        if let locked = look.lockedFolder { return access(path, R_OK | X_OK) == 0 ? folder : locked }
        return tinted(system, light, dark)
    }

    private static let plainThumbnail = thumbnail(NSWorkspace.shared.icon(for: .folder))

    /// 16 by 16 pixels, from the top, which is enough to tell folders apart.
    private static func thumbnail(_ icon: NSImage) -> [UInt8] {
        let bitmap = bitmap(16) { icon.draw(in: $0) }
        return Array(UnsafeBufferPointer(start: bitmap.bitmapData, count: 16 * 16 * 4))
    }
}
