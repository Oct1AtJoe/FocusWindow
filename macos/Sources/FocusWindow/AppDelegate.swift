import AppKit
import Combine
import Foundation

@MainActor
public final class AppDelegate: NSObject, NSApplicationDelegate {
    private var coordinator: WindowCoordinator?
    private var railController: OrbitRailWindowController?
    private var statusBarController: StatusBarController?
    private var appearanceObservation: NSKeyValueObservation?
    private var signalSources: [DispatchSourceSignal] = []

    public func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)

        let coordinator = WindowCoordinator()
        self.coordinator = coordinator

        let railController = OrbitRailWindowController(coordinator: coordinator)
        self.railController = railController

        let statusBar = StatusBarController(coordinator: coordinator) { [weak railController] in
            railController?.showAndFocus()
        }
        self.statusBarController = statusBar

        coordinator.onUnreadSummaryChanged = { [weak statusBar] total, winCount in
            statusBar?.updateUnread(total: total, windows: winCount)
        }
        coordinator.onRequestQuitConfirmed = {
            NSApp.terminate(nil)
        }

        appearanceObservation = NSApp.observe(\.effectiveAppearance, options: [.new]) { [weak coordinator] _, _ in
            Task { @MainActor in
                coordinator?.refreshSystemAppearance()
            }
        }

        installTerminationSignalHandlers()
        coordinator.start()
        railController.showAndFocus()
    }

    public func applicationDidChangeScreenParameters(_ notification: Notification) {
        railController?.handleScreenParametersChanged()
    }

    public func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        railController?.showAndFocus()
        return true
    }

    public func applicationWillTerminate(_ notification: Notification) {
        coordinator?.restoreAllManagedWindowsOnExit()
        railController?.tearDown()
        appearanceObservation?.invalidate()
        appearanceObservation = nil
        for source in signalSources {
            source.cancel()
        }
        signalSources.removeAll()
    }

    private func installTerminationSignalHandlers() {
        for sig in [SIGINT, SIGTERM] {
            signal(sig, SIG_IGN)
            let source = DispatchSource.makeSignalSource(signal: sig, queue: .main)
            source.setEventHandler { [weak self] in
                Task { @MainActor [weak self] in
                    self?.coordinator?.restoreAllManagedWindowsOnExit()
                    NSApp.terminate(nil)
                }
            }
            source.resume()
            signalSources.append(source)
        }
    }
}
