import SwiftUI

/// How Settings shows something that needs attention or went wrong, everywhere: its own section
/// at the top of the page, a filled symbol in a semantic colour (the shape differs too, so colour
/// isn't the only signal), the text, and the fix as a trailing button.
///
///     Section {
///         NoticeRow(.error, "Couldn't check for updates", detail: message) {
///             Button("Try Again") { … }
///         }
///     }
enum NoticeKind {
    /// Something to act on: a key not saved, a folder missing, an important update.
    case attention
    /// Something that failed.
    case error
    /// Something that just worked, after the person asked for it: a license added or checked.
    case success

    var symbol: String {
        switch self {
        case .attention: return "exclamationmark.triangle.fill"
        case .error: return "xmark.octagon.fill"
        case .success: return "checkmark.circle.fill"
        }
    }

    var tint: Color {
        switch self {
        case .attention: return .orange
        case .error: return .red
        case .success: return .green
        }
    }

    /// What VoiceOver says for the symbol.
    var spokenName: String {
        switch self {
        case .attention: return "Attention"
        case .error: return "Error"
        case .success: return "Done"
        }
    }
}

/// The notice's label: symbol, title and an optional second line, as a form row's label.
struct NoticeLabel: View {
    let kind: NoticeKind
    let title: String
    var detail: String?

    init(_ kind: NoticeKind, _ title: String, detail: String? = nil) {
        self.kind = kind; self.title = title; self.detail = detail
    }

    var body: some View {
        Label {
            Text(title)
            if let detail { Text(detail).fixedSize(horizontal: false, vertical: true) }
        } icon: {
            Image(systemName: kind.symbol)
                .foregroundStyle(kind.tint)
                .accessibilityLabel(kind.spokenName)
        }
    }
}

/// A notice row, with its action (if any) trailing.
struct NoticeRow<Action: View>: View {
    let kind: NoticeKind
    let title: String
    var detail: String?
    @ViewBuilder var action: () -> Action

    init(_ kind: NoticeKind, _ title: String, detail: String? = nil, @ViewBuilder action: @escaping () -> Action) {
        self.kind = kind; self.title = title; self.detail = detail; self.action = action
    }

    var body: some View {
        LabeledContent {
            action()
        } label: {
            NoticeLabel(kind, title, detail: detail)
        }
    }
}

extension NoticeRow where Action == EmptyView {
    init(_ kind: NoticeKind, _ title: String, detail: String? = nil) {
        self.init(kind, title, detail: detail) { EmptyView() }
    }
}

/// A section footer: secondary footnote text, aligned to the leading edge. A bare `Text` in a
/// grouped form's footer is laid out like the value column and wraps right-aligned.
struct FormFooter: View {
    let text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text)
            .font(.footnote)
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.leading)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}
