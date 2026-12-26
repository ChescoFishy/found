import AppKit

/// How Found looks. Files carry the color; everything around them stays quiet.
/// The theme decides how that is done; views read it here.
enum Style {
    /// Posted once everything here is the new theme's.
    static let changed = Notification.Name("FoundStyleChanged")
    /// The theme, worked out once. Everything in it is ready to use.
    private(set) static var look = Look(.named(Preferences.theme))

    static func use(_ theme: Theme) {
        guard theme.id != look.theme.id else { return }
        Preferences.theme = theme.id
        look = Look(theme)
        NotificationCenter.default.post(name: changed, object: nil)
    }

    static var rowHeight: CGFloat { look.theme.list.rowHeight }
    /// Selection, hover and drop shapes share one softness.
    static let corner: CGFloat = 8
    static var hover: NSColor { look.hover }
    static var pressed: NSColor { look.pressed }
    /// Hidden files, and files that were cut and are about to leave.
    static let faded: CGFloat = 0.45

    /// How large the sidebar's rows are.
    enum SidebarSize: String, Codable, CaseIterable {
        case small, medium, large

        var rowHeight: CGFloat { switch self { case .small: 20; case .medium: 24; case .large: 32 } }
        var font: NSFont {
            switch self { case .small: .systemFont(ofSize: 11); case .medium: .systemFont(ofSize: 13); case .large: .systemFont(ofSize: 15) }
        }
        /// What a theme adds to its own sizes.
        var step: CGFloat { switch self { case .small: -2; case .medium: 0; case .large: 2 } }
        private var symbolSize: CGFloat { switch self { case .small: 11; case .medium: 13; case .large: 18 } }
        var symbol: NSImage.SymbolConfiguration { .init(pointSize: symbolSize, weight: .regular) }
        /// Symbols of different widths share one column, so the names line up.
        var symbolWidth: CGFloat { switch self { case .small: 17; case .medium: 20; case .large: 26 } }
    }

    /// The surface of things that float over a window: glass where macOS has it.
    static func floating(_ content: NSView, corner: CGFloat = 22) -> NSView {
        if #available(macOS 26, *) {
            let glass = NSGlassEffectView()
            // A theme's text was chosen for its own surface, so bring that along.
            if !look.isSystem { glass.tintColor = look.panel }
            glass.cornerRadius = corner
            glass.contentView = content
            return glass
        }
        let blur = NSVisualEffectView()
        blur.material = .popover
        blur.state = .active
        blur.wantsLayer = true
        blur.layer?.cornerRadius = min(corner, 12)
        blur.layer?.cornerCurve = .continuous
        blur.layer?.masksToBounds = true
        content.frame = blur.bounds
        content.autoresizingMask = [.width, .height]
        blur.addSubview(content)
        return blur
    }

    private static let attributes: [NSTextAlignment: [NSAttributedString.Key: Any]] = {
        var all: [NSTextAlignment: [NSAttributedString.Key: Any]] = [:]
        for alignment in [NSTextAlignment.left, .center] {
            let paragraph = NSMutableParagraphStyle()
            paragraph.alignment = alignment
            paragraph.lineBreakMode = alignment == .left ? .byTruncatingMiddle : .byWordWrapping
            all[alignment] = [.paragraphStyle: paragraph]
        }
        return all
    }()

    /// A file's name with its extension stepped back: what a file is called
    /// matters more than its type, which the icon already shows.
    static func fileName(
        _ name: String, font: NSFont, alignment: NSTextAlignment, dimsExtension: Bool, isChosen: Bool = false
    ) -> NSAttributedString {
        var base = attributes[alignment]!
        base[.font] = font
        base[.foregroundColor] = isChosen ? look.selectionInk : look.ink
        let text = NSMutableAttributedString(string: name, attributes: base)
        let length = name.fileExtension.utf16.count
        if dimsExtension, length > 0, length + 1 < text.length {
            text.addAttribute(
                .foregroundColor, value: isChosen ? look.selectionInkSoft : look.inkSoft,
                range: NSRange(location: text.length - length - 1, length: length + 1))
        }
        return text
    }
}

/// How Found moves. The next folder comes in from the side you are heading to,
/// and what you act on lifts off its place.
///
/// Everything here animates layer transforms and opacity. The window server
/// runs those by itself: the app does its layout once, up front, and is free
/// to take the next key press while they play. The real views are always in
/// their final state, so cutting an animation short is never wrong.
enum Motion {
    /// Small acknowledgements: hover, a chip, a panel going away.
    static var quick: TimeInterval { Style.look.theme.motion.quick }
    /// Things that travel: folders, panes, rows.
    static var standard: TimeInterval { Style.look.theme.motion.standard }
    /// Leaves at once and lands softly, so it never feels like waiting.
    static var settle: CAMediaTimingFunction { Style.look.settle }
    /// More than this is a new list, not a few rows changing places.
    static let mostRows = 60

    static var isReduced: Bool { isOff || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
    /// Turned off in Found's own settings: not even fades.
    private static var isOff: Bool { !Preferences.animates }

    // MARK: Lists

    static var rowsIn: NSTableView.AnimationOptions { isReduced ? .effectFade : [.effectFade, .slideDown] }
    static var rowsOut: NSTableView.AnimationOptions { isReduced ? .effectFade : [.effectFade, .slideUp] }

    /// Run row changes with Found's timing, or at once if there are too many.
    static func changeRows(animated: Bool, _ changes: () -> Void) {
        NSAnimationContext.runAnimationGroup { context in
            context.duration = animated && !isOff ? standard : 0
            context.timingFunction = settle
            changes()
        }
    }

    // MARK: Whole views

    enum Heading { case inward, outward, elsewhere }

    /// Cross-fade `holder` from what it shows now to what it is about to show,
    /// with `content` sliding in from where you are heading. The old picture is
    /// kept by the window server; nothing is drawn twice.
    static func replace(_ content: NSView, in holder: NSView, heading: Heading) {
        // The old names are gone before the new ones are at rest: two lists on
        // top of each other can't be read.
        crossFade(holder, duration: quick)
        guard heading != .elsewhere, !isReduced else { return }
        let travel = Style.look.theme.motion.travel
        slide(content, from: CGVector(dx: heading == .inward ? travel : -travel, dy: 0))
    }

    static func crossFade(_ view: NSView, duration: TimeInterval = standard) {
        guard !isOff else { return }
        let fade = CATransition()
        fade.type = .fade
        fade.duration = duration
        fade.timingFunction = settle
        view.layer?.add(fade, forKey: "crossFade")
    }

    /// Bring a view in from `offset` (in its own coordinates) to where it is.
    static func slide(_ view: NSView, from offset: CGVector, duration: TimeInterval = standard) {
        guard !isReduced else { return }
        let move = animation("transform.translation", from: NSValue(size: NSSize(width: offset.dx, height: offset.dy)), duration)
        move.toValue = NSValue(size: .zero)
        view.layer?.add(move, forKey: "slide")
    }

    /// The view is already in its new place; show it traveling from the old one.
    /// Glides add up, so a new one can start while the last still runs.
    static func glide(_ view: NSView, by offset: CGVector) {
        guard !isReduced, offset != .zero else { return }
        let move = animation("position", from: NSValue(point: NSPoint(x: offset.dx, y: offset.dy)), standard)
        move.toValue = NSValue(point: .zero)
        move.isAdditive = true
        view.layer?.add(move, forKey: nil)
    }

    /// Fade a view in, coming from slightly away and slightly smaller.
    static func arrive(
        _ view: NSView, from offset: CGVector = .zero, scale: CGFloat = 1, duration: TimeInterval = standard
    ) {
        guard !isOff else {
            view.layer?.removeAnimation(forKey: "leave")
            return
        }
        // Scaling needs the size; anything else can wait for the normal layout.
        if scale != 1 { view.layoutSubtreeIfNeeded() }
        guard let layer = view.layer else { return }
        layer.removeAnimation(forKey: "leave")
        layer.add(animation("opacity", from: 0, duration), forKey: "arrive")
        guard !isReduced else { return }
        layer.add(
            animation("transform", from: NSValue(caTransform3D: transform(of: layer, offset, scale)), duration),
            forKey: "arrive.transform")
    }

    /// Fade a view out, then call `done`, which hides or removes it. `done` is
    /// not called if the view came back in the meantime.
    static func leave(
        _ view: NSView, to offset: CGVector = .zero, scale: CGFloat = 1,
        duration: TimeInterval = quick, then done: @escaping () -> Void
    ) {
        guard let layer = view.layer, view.window != nil, !isOff else { return done() }
        CATransaction.begin()
        CATransaction.setCompletionBlock { [weak layer] in
            guard layer?.animation(forKey: "leave") != nil else { return }
            layer?.removeAnimation(forKey: "leave")
            done()
        }
        let group = CAAnimationGroup()
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.toValue = 0
        let move = CABasicAnimation(keyPath: "transform")
        move.toValue = NSValue(caTransform3D: isReduced ? CATransform3DIdentity : transform(of: layer, offset, scale))
        group.animations = [fade, move]
        group.duration = duration
        group.timingFunction = CAMediaTimingFunction(name: .easeIn)
        // Stays gone until `done` has taken the view away.
        group.fillMode = .forwards
        group.isRemovedOnCompletion = false
        layer.add(group, forKey: "leave")
        CATransaction.commit()
    }

    private static func animation(_ keyPath: String, from: Any, _ duration: TimeInterval) -> CABasicAnimation {
        let animation = CABasicAnimation(keyPath: keyPath)
        animation.fromValue = from
        animation.duration = duration
        animation.timingFunction = settle
        return animation
    }

    /// Scaling happens around the anchor point, which AppKit puts in a corner.
    private static func transform(of layer: CALayer, _ offset: CGVector, _ scale: CGFloat) -> CATransform3D {
        let x = (0.5 - layer.anchorPoint.x) * layer.bounds.width
        let y = (0.5 - layer.anchorPoint.y) * layer.bounds.height
        let moved = CATransform3DMakeTranslation(offset.dx + x * (1 - scale), offset.dy + y * (1 - scale), 0)
        return CATransform3DScale(moved, scale, scale, 1)
    }

    // MARK: Files

    /// A file's icon as it is on screen, with its place in the window.
    struct Icon {
        let path: String
        let image: NSImage
        let frame: CGRect
    }

    /// An icon that floats over a window for a moment.
    private final class Flight: StillLayer {}

    /// Fly each icon from one frame to another above everything else.
    static func fly(_ flights: [(icon: Icon, to: CGRect)], over view: NSView, fadesOut: Bool, duration: TimeInterval = standard) {
        guard !isReduced, !flights.isEmpty, let host = view.window?.contentView?.superview?.layer else { return }
        host.sublayers?.filter { $0 is Flight }.forEach { $0.removeFromSuperlayer() }
        let sky = Flight()
        sky.zPosition = 1000
        sky.frame = host.bounds
        CATransaction.begin()
        CATransaction.setCompletionBlock { sky.removeFromSuperlayer() }
        for (icon, to) in flights.prefix(mostRows) {
            let layer = Flight()
            let larger = icon.frame.width > to.width ? icon.frame : to
            layer.contents = picture(icon.image, side: max(larger.width, larger.height), scale: host.contentsScale)
            layer.contentsGravity = .resizeAspect
            layer.bounds = CGRect(origin: .zero, size: to.size)
            layer.position = CGPoint(x: to.midX, y: to.midY)
            let move = animation("position", from: NSValue(point: CGPoint(x: icon.frame.midX, y: icon.frame.midY)), duration)
            let grow = animation("transform.scale", from: icon.frame.width / max(to.width, 1), duration)
            layer.add(move, forKey: "move")
            layer.add(grow, forKey: "grow")
            if fadesOut {
                layer.opacity = 0
                let fade = CABasicAnimation(keyPath: "opacity")
                fade.fromValue = 0.9
                fade.duration = duration
                fade.timingFunction = CAMediaTimingFunction(name: .easeIn)
                layer.add(fade, forKey: "fade")
            }
            sky.addSublayer(layer)
        }
        host.addSublayer(sky)
        CATransaction.commit()
    }

    /// Keep a view out of sight while its icon is still flying to it.
    static func holdBack(_ view: NSView, duration: TimeInterval = standard) {
        guard !isReduced else { return }
        let hold = CABasicAnimation(keyPath: "opacity")
        hold.fromValue = 0
        hold.toValue = 0
        hold.duration = duration
        view.layer?.add(hold, forKey: "holdBack")
    }

    /// Something was taken from these files (a copy) or done with them (opened):
    /// their icons rise off the page and fade.
    static func lift(_ icons: [Icon], over view: NSView, scale: CGFloat) {
        fly(icons.map { icon in
            let grow = (scale - 1) / 2
            return (icon, icon.frame.insetBy(dx: -icon.frame.width * grow, dy: -icon.frame.height * grow))
        }, over: view, fadesOut: true, duration: scale > 1.6 ? 0.28 : standard)
    }

    /// The representation of an icon that is sharp at this size.
    static func picture(_ image: NSImage, side: CGFloat, scale: CGFloat) -> Any? {
        let image = image.settled(isDark: Look.isDark(NSApp.effectiveAppearance))
        let largest = max(image.size.width, image.size.height, 1)
        return image.layerContents(forContentsScale: max(scale * side / largest, scale))
    }

    // MARK: Touch

    /// A tap in the trackpad when something snaps into place or hits its end.
    static func tap(_ pattern: NSHapticFeedbackManager.FeedbackPattern = .alignment) {
        NSHapticFeedbackManager.defaultPerformer.perform(pattern, performanceTime: .now)
    }
}

/// A layer that only moves when told to. Core Animation fades and slides its
/// own layers on every change, which would blend one file's icon into another's.
class StillLayer: CALayer {
    override func action(forKey event: String) -> CAAction? { NSNull() }
}

extension NSRect {
    func distance(to point: NSPoint) -> CGFloat { hypot(midX - point.x, midY - point.y) }
}
