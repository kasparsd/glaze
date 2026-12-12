import AppKit
import GlazeCore

/// The menu bar icon: the mono Glaze muffin, with a small badge for the state. It is a template
/// image, so the system tints it for light and dark menu bars and Increase Contrast like any
/// system glyph (HIG: The menu bar, "use a template image"; Icons). A custom mark instead of an SF
/// Symbol because the status item is how people find Glaze, and a generic cloud or checkmark
/// doesn't say which app it is. The state also reads in words: the menu's first line and the
/// image's accessibility description.
///
/// The shapes are the logo's own paths (`apps/mocks/src/lib/ui/Logo.svelte`, `mono`), and the
/// badges follow the mocks' tray icon (`apps/mocks/src/lib/shells/TrayIcon.svelte`).
public enum MenuBarIcon {
    public enum Badge: Equatable, CaseIterable {
        case none
        /// Something to do: an exclamation mark in a circle.
        case alert
        /// Paused: two bars in a circle.
        case pause
        /// Not running or not set up: the muffin at half strength.
        case off
        /// Backing up: a small open ring.
        case busy
    }

    public static func badge(for state: OverallState) -> Badge {
        switch state {
        case .needsAttention, .needsFullDiskAccess, .movedToAnotherMac, .needsSetupFinish: return .alert
        case .paused: return .pause
        case .notSetUp, .daemonStopped: return .off
        case .backingUp, .firstBackup: return .busy
        case .backedUp, .uploadedToBackblaze, .backedUpAndUploaded: return .none
        }
    }

    /// The image for `state`, 18 pt square (the menu bar's glyph size), drawn at any scale.
    public static func image(for state: OverallState) -> NSImage {
        image(badge: badge(for: state), description: state.accessibilityLabel)
    }

    public static func image(badge: Badge, description: String = "Glaze", size: CGFloat = 18) -> NSImage {
        let image = NSImage(size: NSSize(width: size, height: size), flipped: true) { rect in
            guard let cg = NSGraphicsContext.current?.cgContext else { return false }
            draw(badge: badge, in: cg, side: rect.width)
            return true
        }
        image.isTemplate = true
        image.accessibilityDescription = description
        return image
    }

    // The logo's mono paths, in its 64-unit space; `viewBox` is the mono crop.
    private static let glaze = "M6 33C6 18 18 8 32 8S58 18 58 33C58 38 55 40.5 51.5 40.5C48 40.5 47.5 36.5 44 36.5C40 36.5 41.5 47 36.5 47C31.5 47 33 36.5 29 36.5C25 36.5 24.5 42.5 20 42.5C16 42.5 16.5 37.5 12.5 37.5C9 37.5 6 36.5 6 33Z"
    private static let cup = "M12.5 35L16.8 50Q17.8 53.5 21.8 53.5H42.2Q46.2 53.5 47.2 50L51.5 35Z"
    private static let shine = "M14.5 27C16 20.5 20.5 16 26.5 14.5"
    private static let viewBox = CGRect(x: 3.5, y: 2.25, width: 57, height: 57)

    private static func draw(badge: Badge, in cg: CGContext, side: CGFloat) {
        cg.saveGState()
        if badge == .off { cg.setAlpha(0.5) }
        // A layer, so the cut-outs below only clear the muffin.
        cg.beginTransparencyLayer(auxiliaryInfo: nil)

        cg.saveGState()
        let k = side / viewBox.width
        cg.scaleBy(x: k, y: k)
        cg.translateBy(x: -viewBox.minX, y: -viewBox.minY)
        let glazePath = SVGPath.cgPath(glaze)
        // The cup, then a clear gap around the glaze, then the glaze with its shine cut out.
        cg.addPath(SVGPath.cgPath(cup)); cg.fillPath()
        cg.setBlendMode(.clear)
        cg.addPath(glazePath); cg.setLineWidth(5.5); cg.setLineJoin(.round); cg.strokePath()
        cg.setBlendMode(.normal)
        cg.addPath(glazePath); cg.fillPath()
        cg.setBlendMode(.clear)
        cg.addPath(SVGPath.cgPath(shine)); cg.setLineWidth(4.5); cg.setLineCap(.round); cg.strokePath()
        cg.restoreGState()

        // Badges sit in the lower right corner, inside the square, in a hole cut from the muffin
        // so they read on any bar.
        let r = side * 0.235, line = side * 0.075
        let centre = CGPoint(x: side - r - line / 2, y: side - r - line / 2)
        let hole = r + side * 0.11
        func cutHole() {
            cg.setBlendMode(.clear)
            cg.fillEllipse(in: CGRect(x: centre.x - hole, y: centre.y - hole, width: hole * 2, height: hole * 2))
            cg.setBlendMode(.normal)
        }
        cg.setLineCap(.round)
        switch badge {
        case .alert, .pause:
            cutHole()
            cg.setLineWidth(line)
            cg.strokeEllipse(in: CGRect(x: centre.x - r, y: centre.y - r, width: r * 2, height: r * 2))
            let u = r / 8.75 // the mocks' badge: a circle of radius 8.75 in 20 units
            if badge == .pause {
                cg.setLineWidth(2.4 * u)
                for x in [-2.4, 2.4] {
                    cg.move(to: CGPoint(x: centre.x + x * u, y: centre.y - 3.6 * u))
                    cg.addLine(to: CGPoint(x: centre.x + x * u, y: centre.y + 3.6 * u))
                }
            } else {
                cg.setLineWidth(2.6 * u)
                cg.move(to: CGPoint(x: centre.x, y: centre.y - 4.4 * u))
                cg.addLine(to: CGPoint(x: centre.x, y: centre.y + 0.6 * u))
                cg.move(to: CGPoint(x: centre.x, y: centre.y + 4.2 * u))
                cg.addLine(to: CGPoint(x: centre.x, y: centre.y + 4.3 * u))
            }
            cg.strokePath()
        case .busy:
            cutHole()
            cg.setLineWidth(line * 1.15)
            cg.addArc(center: centre, radius: r * 0.8, startAngle: -.pi / 2, endAngle: .pi, clockwise: false)
            cg.strokePath()
        case .none, .off:
            break
        }
        cg.endTransparencyLayer()
        cg.restoreGState()
    }
}

/// Just enough of SVG path syntax for the logo: absolute M, L, H, V, C, S, Q and Z.
enum SVGPath {
    static func cgPath(_ d: String) -> CGPath {
        let path = CGMutablePath()
        var numbers: [CGFloat] = []
        var command: Character = " "
        var lastControl: CGPoint?
        func flush() {
            var n = numbers[...]
            func take(_ count: Int) -> [CGFloat]? {
                guard n.count >= count else { return nil }
                defer { n = n.dropFirst(count) }
                return Array(n.prefix(count))
            }
            while true {
                let before = n.count
                let current = path.isEmpty ? .zero : path.currentPoint
                var control: CGPoint? // the second control point of a cubic, for a following S
                switch command {
                case "M": if let p = take(2) { path.move(to: CGPoint(x: p[0], y: p[1])) }
                case "L": if let p = take(2) { path.addLine(to: CGPoint(x: p[0], y: p[1])) }
                case "H": if let p = take(1) { path.addLine(to: CGPoint(x: p[0], y: current.y)) }
                case "V": if let p = take(1) { path.addLine(to: CGPoint(x: current.x, y: p[0])) }
                case "C":
                    if let p = take(6) {
                        control = CGPoint(x: p[2], y: p[3])
                        path.addCurve(to: CGPoint(x: p[4], y: p[5]), control1: CGPoint(x: p[0], y: p[1]), control2: control!)
                    }
                case "S":
                    if let p = take(4) {
                        let c1 = lastControl.map { CGPoint(x: 2 * current.x - $0.x, y: 2 * current.y - $0.y) } ?? current
                        control = CGPoint(x: p[0], y: p[1])
                        path.addCurve(to: CGPoint(x: p[2], y: p[3]), control1: c1, control2: control!)
                    }
                case "Q":
                    if let p = take(4) { path.addQuadCurve(to: CGPoint(x: p[2], y: p[3]), control: CGPoint(x: p[0], y: p[1])) }
                case "Z": path.closeSubpath()
                default: break
                }
                lastControl = control
                // One pass for Z; otherwise repeat while numbers remain (implicit repeats).
                if command == "Z" || n.isEmpty || n.count == before { break }
            }
            numbers = []
        }
        var token = ""
        func endNumber() { if let v = Double(token) { numbers.append(CGFloat(v)) }; token = "" }
        for ch in d {
            if ch.isLetter {
                endNumber()
                if command != " " { flush() }
                command = ch
            } else if ch == " " || ch == "," {
                endNumber()
            } else if ch == "-" && !token.isEmpty {
                endNumber(); token = "-"
            } else {
                token.append(ch)
            }
        }
        endNumber()
        flush()
        return path
    }
}
