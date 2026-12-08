import SwiftUI

/// Availability wrappers for the Liquid Glass era (macOS 26+). Older systems get a material
/// or a plain fill, never a second copy of the view tree.
extension View {
    /// A glass surface on macOS 26+, a thin material (plus hairline on Increase Contrast) before that.
    func glazeSurface<S: InsettableShape>(in shape: S, tint: Color? = nil, interactive: Bool = false) -> some View {
        modifier(GlazeSurface(shape: shape, tint: tint, interactive: interactive))
    }
}

private struct GlazeSurface<S: InsettableShape>: ViewModifier {
    let shape: S
    let tint: Color?
    let interactive: Bool
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        if #available(macOS 26, *) {
            content
                .glassEffect(.regular.tint(tint).interactive(interactive), in: shape)
                .overlay { if contrast == .increased { shape.strokeBorder(.primary.opacity(0.5), lineWidth: 1) } }
        } else {
            content
                .background(shape.fill(.regularMaterial))
                .background(shape.fill((tint ?? .clear).opacity(0.15)))
                .overlay(shape.strokeBorder(.primary.opacity(contrast == .increased ? 0.5 : 0.1), lineWidth: contrast == .increased ? 1 : 0.5))
        }
    }
}

/// Prominent / secondary action buttons: glass on macOS 26+, bordered before.
struct GlazeButtonStyle: ViewModifier {
    let prominent: Bool
    func body(content: Content) -> some View {
        if #available(macOS 26, *) {
            if prominent { content.buttonStyle(.glassProminent) } else { content.buttonStyle(.glass) }
        } else {
            if prominent { content.buttonStyle(.borderedProminent) } else { content.buttonStyle(.bordered) }
        }
    }
}

extension View {
    func glazeButton(prominent: Bool) -> some View { modifier(GlazeButtonStyle(prominent: prominent)) }

    /// Pulse the symbol while work is in flight, unless Reduce Motion is on.
    @ViewBuilder public func glazeActivityPulse(_ active: Bool, reduceMotion: Bool) -> some View {
        if #available(macOS 15, *) { self.symbolEffect(.pulse, options: .repeating, isActive: active && !reduceMotion) }
        else { self }
    }
}

extension View {
    /// Cross-fade between symbols when the step changes (macOS 14+), unless Reduce Motion is on.
    @ViewBuilder func glazeSymbolReplace(reduceMotion: Bool) -> some View {
        if #available(macOS 14, *), !reduceMotion { self.contentTransition(.symbolEffect(.replace)) } else { self }
    }
}

/// Snapshot-only stand-in for a system glass button (ImageRenderer cannot draw AppKit buttons).
struct DrawnButtonLook<Label: View>: View {
    let prominent: Bool
    var enabled = true
    @ViewBuilder var label: Label
    var body: some View {
        // A disabled look-alike drops its tint: glass ignores `opacity`, so dimming alone wouldn't show.
        let tinted = prominent && enabled
        label
            .font(.body.weight(prominent ? .medium : .regular))
            .foregroundStyle(tinted && Self.glass ? AnyShapeStyle(.white) : AnyShapeStyle(.primary.opacity(enabled ? 1 : 0.4)))
            .padding(.horizontal, 18).padding(.vertical, 8)
            .glazeSurface(in: Capsule(), tint: tinted ? .accentColor : nil)
    }
    private static var glass: Bool { if #available(macOS 26, *) { return true } else { return false } }
}
