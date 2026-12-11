import SwiftUI
import GlazeCore

/// Setup in a window of its own (HIG: Windows). Each run gets a fresh coordinator; what it is for
/// comes from `store.setupRequest`.
public struct SetupWindow: View {
    public static let id = "setup"

    @ObservedObject var store: StatusStore
    let makeSetup: () -> SetupCoordinator
    @State private var setup: SetupCoordinator?
    @Environment(\.dismiss) private var dismiss

    public init(store: StatusStore, makeSetup: @escaping () -> SetupCoordinator) {
        self.store = store
        self.makeSetup = makeSetup
    }

    public var body: some View {
        Group {
            if let setup {
                SetupView(setup: setup, onClose: { finish(); dismiss() })
                    .id(ObjectIdentifier(setup))
            } else {
                Color.clear.frame(width: 520, height: 320)
            }
        }
        .onAppear(perform: start)
        .onChange(of: store.setupRequest) { request in
            if request != nil { start() }
        }
        // The window's close button. A recovery key not yet confirmed stays with the app.
        .onDisappear(perform: finish)
    }

    private func start() {
        let request = store.setupRequest
        if request != nil { store.clearSetupRequest() }
        // One run at a time: a request while one is up changes nothing.
        guard setup == nil else { return }
        let coordinator = makeSetup()
        let resumed = coordinator.resume(report: store.report, request: request ?? .start,
                                         pending: store.pendingRecoveryKey)
        // With no backup yet there is always something to do.
        guard resumed || store.registeredBackups.isEmpty else { dismiss(); return }
        setup = coordinator
        store.setSetupVisible(true)
    }

    /// Finished, cancelled or closed. A backup that got as far as signing in is registered, so
    /// Settings shows it. A backup that is still starting carries on, and the window keeps it.
    private func finish() {
        guard let setup, setup.step != .finishing else { return }
        if setup.registration != nil, let name = setup.backupInUse { store.selectedBackup = name }
        setup.reset()
        self.setup = nil
        store.setSetupVisible(false)
        Task { await store.refresh() }
    }
}
