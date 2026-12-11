import SwiftUI

// Availability helpers. The views use standard components (Form, Table, List, Toggle, Picker, Button
// styles, toolbars, searchable, inspector); the system draws Liquid Glass for them on macOS 26 and
// the classic look before. Nothing here draws glass by hand. What remains is gating for APIs that
// are newer than the macOS 13 deployment target.

private struct LegacyStyleKey: EnvironmentKey {
    static var defaultValue: Bool { if #available(macOS 26, *) { return false } else { return true } }
}

public extension EnvironmentValues {
    /// True before macOS 26. The views read this to choose between the Liquid Glass era choice and the
    /// classic one where a choice is ours to make (today: button shape). The snapshot tool sets it to
    /// render the legacy path on a newer system; the app itself never does.
    var glazeLegacyStyle: Bool {
        get { self[LegacyStyleKey.self] }
        set { self[LegacyStyleKey.self] = newValue }
    }
}

extension View {
    /// Capsule buttons are the macOS 26 shape for large controls; before that, the standard rounded rectangle.
    @ViewBuilder func glazeButtonShape(legacy: Bool) -> some View {
        if #available(macOS 14, *), !legacy { self.buttonBorderShape(.capsule) } else { self }
    }

    /// A settings sidebar stays put, so it has no button to hide it. Before macOS 14 the system's
    /// button can't be removed.
    @ViewBuilder func glazeNoSidebarToggle() -> some View {
        if #available(macOS 14, *) { self.toolbar(removing: .sidebarToggle) } else { self }
    }

    /// Pulse the symbol while work is in flight, unless Reduce Motion is on.
    @ViewBuilder public func glazeActivityPulse(_ active: Bool, reduceMotion: Bool) -> some View {
        if #available(macOS 15, *) { self.symbolEffect(.pulse, options: .repeating, isActive: active && !reduceMotion) }
        else { self }
    }

    /// Cross-fade between symbols when the step changes (macOS 14+), unless Reduce Motion is on.
    @ViewBuilder func glazeSymbolReplace(reduceMotion: Bool) -> some View {
        if #available(macOS 14, *), !reduceMotion { self.contentTransition(.symbolEffect(.replace)) } else { self }
    }

    /// A trailing detail pane: the system inspector on macOS 14+, a plain split pane before.
    @ViewBuilder func glazeInspector<Content: View>(isPresented: Binding<Bool>, width: CGFloat = 300,
                                                    @ViewBuilder content: () -> Content) -> some View {
        if #available(macOS 14, *) {
            self.inspector(isPresented: isPresented) { content().inspectorColumnWidth(min: 260, ideal: width, max: 400) }
        } else {
            HSplitView {
                self.frame(minWidth: 380, maxWidth: .infinity, maxHeight: .infinity)
                if isPresented.wrappedValue { content().frame(minWidth: 240, idealWidth: width, maxWidth: 400, maxHeight: .infinity) }
            }
        }
    }
}

/// Empty and no-results states: `ContentUnavailableView` on macOS 14+, the same shape by hand before.
struct GlazeEmptyState<Actions: View>: View {
    let title: String
    var symbol: String?
    var detail: String?
    @ViewBuilder var actions: Actions

    var body: some View {
        if #available(macOS 14, *) {
            ContentUnavailableView {
                if let symbol { Label(title, systemImage: symbol) } else { Text(title) }
            } description: {
                if let detail { Text(detail) }
            } actions: { actions }
        } else {
            VStack(spacing: 10) {
                if let symbol { Image(systemName: symbol).font(.largeTitle).foregroundStyle(.secondary) }
                Text(title).font(.title3.weight(.semibold))
                if let detail { Text(detail).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center) }
                actions
            }
            .padding(30)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

extension GlazeEmptyState where Actions == EmptyView {
    init(title: String, symbol: String? = nil, detail: String? = nil) {
        self.init(title: title, symbol: symbol, detail: detail) { EmptyView() }
    }
}
