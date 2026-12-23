import AppKit
import Combine
import SwiftUI

@MainActor
public final class OrbitRailWindow: NSWindow {
    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { true }
}

@MainActor
public final class OrbitRailWindowController: NSObject, NSWindowDelegate {
    public let window: OrbitRailWindow
    private let coordinator: WindowCoordinator
    private var keyMonitor: Any?
    private var modalWindow: NSWindow?
    private var cancellables: Set<AnyCancellable> = []

    public init(coordinator: WindowCoordinator) {
        self.coordinator = coordinator
        let initialFrame = coordinator.initialRailAppKitFrame()
        let win = OrbitRailWindow(
            contentRect: initialFrame,
            styleMask: [.borderless, .resizable],
            backing: .buffered,
            defer: false
        )
        win.isOpaque = false
        win.backgroundColor = .clear
        win.hasShadow = true
        win.isMovableByWindowBackground = true
        win.level = .normal
        win.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
        win.minSize = NSSize(width: OrbitMetrics.sideCollapsedWidth, height: OrbitMetrics.minRailHeight)
        win.maxSize = NSSize(width: OrbitMetrics.sideOpenWidth, height: 3200)
        win.title = "Focus Window"
        self.window = win
        super.init()

        win.delegate = self
        let hostingView = NSHostingView(rootView: OrbitRailView(coordinator: coordinator))
        win.contentView = hostingView

        coordinator.onRailFrameRequested = { [weak self] targetFrame, animate in
            guard let self else { return }
            self.window.setFrame(targetFrame, display: true, animate: animate)
        }
        coordinator.onOrderRailFront = { [weak self] in
            self?.window.orderFrontRegardless()
        }

        coordinator.$activeSheet
            .receive(on: RunLoop.main)
            .sink { [weak self] sheet in
                self?.syncModalSheet(sheet)
            }
            .store(in: &cancellables)

        installKeyboardMonitor()
    }

    public func tearDown() {
        if let keyMonitor {
            NSEvent.removeMonitor(keyMonitor)
            self.keyMonitor = nil
        }
        if let modalWindow {
            modalWindow.delegate = nil
            modalWindow.close()
            self.modalWindow = nil
        }
        cancellables.removeAll()
    }

    public func showAndFocus() {
        if #available(macOS 14.0, *) {
            NSApp.activate()
        } else {
            NSApp.activate(options: [.activateIgnoringOtherApps])
        }
        window.makeKeyAndOrderFront(nil)
    }

    public func handleScreenParametersChanged() {
        coordinator.handleScreenParametersChanged(currentRailAppKitFrame: window.frame)
    }

    // MARK: - NSWindowDelegate

    public func windowDidMove(_ notification: Notification) {
        guard notification.object as? NSWindow === window else { return }
        coordinator.handleRailWindowFrameChanged(railAppKitFrame: window.frame)
    }

    public func windowDidResize(_ notification: Notification) {
        guard notification.object as? NSWindow === window else { return }
        // 锁定宽度为当前收展状态，仅允许垂直高度联动缩放。
        let expectedWidth = OrbitMetrics.railWidth(collapsed: coordinator.collapsed)
        var frame = window.frame
        if abs(frame.width - expectedWidth) > 0.5 {
            frame.size.width = expectedWidth
            window.setFrame(frame, display: true)
        }
        coordinator.handleRailWindowFrameChanged(railAppKitFrame: window.frame)
    }

    public func windowWillClose(_ notification: Notification) {
        if notification.object as? NSWindow === modalWindow {
            modalWindow = nil
            if coordinator.activeSheet != nil {
                coordinator.activeSheet = nil
            }
        }
    }

    // MARK: - 独立居中浮层弹窗（不受 88pt 收起宽度限制）

    private func syncModalSheet(_ sheet: ActiveSheet?) {
        if let modalWindow {
            modalWindow.delegate = nil
            modalWindow.close()
            self.modalWindow = nil
        }
        guard let sheet else { return }

        let size: NSSize
        switch sheet {
        case .addAccount:
            size = NSSize(width: 440, height: 460)
        case .editAccount:
            size = NSSize(width: 430, height: 480)
        case .settings:
            size = NSSize(width: 440, height: 480)
        case .manageWindows:
            size = NSSize(width: 500, height: 460)
        case .shortcuts:
            size = NSSize(width: 450, height: 440)
        case .confirmQuit:
            size = NSSize(width: 390, height: 220)
        }

        let panel = NSPanel(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.titled, .closable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        panel.titleVisibility = .hidden
        panel.titlebarAppearsTransparent = true
        panel.isMovableByWindowBackground = true
        panel.level = .floating
        panel.center()
        panel.isReleasedWhenClosed = false
        panel.delegate = self
        panel.contentView = NSHostingView(
            rootView: ModalSheetHostView(sheet: sheet, coordinator: coordinator)
        )
        panel.makeKeyAndOrderFront(nil)
        if #available(macOS 14.0, *) {
            NSApp.activate()
        } else {
            NSApp.activate(options: [.activateIgnoringOtherApps])
        }
        self.modalWindow = panel
    }

    // MARK: - 侧栏快捷键（仅在焦点位于侧栏且非文本输入时生效）

    private func installKeyboardMonitor() {
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            MainActor.assumeIsolated {
                guard let self else { return event }
                return self.handleLocalKeyEvent(event)
            }
        }
    }

    private func handleLocalKeyEvent(_ event: NSEvent) -> NSEvent? {
        if event.keyCode == 53 { // Esc
            if coordinator.activeSheet != nil {
                coordinator.activeSheet = nil
                return nil
            }
            return event
        }

        // 文本输入中不抢占快捷键。
        if NSApp.keyWindow?.firstResponder is NSTextView {
            return event
        }
        guard NSApp.keyWindow === window else {
            return event
        }

        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        let chars = event.charactersIgnoringModifiers?.lowercased() ?? ""

        if flags == .option && chars == "b" {
            coordinator.toggleCollapsed()
            return nil
        }
        if flags == .option && chars == "u" {
            coordinator.toggleOnlyUnread()
            return nil
        }
        if flags == .option && event.keyCode == 125 { // Option + Down
            coordinator.jumpToNextUnread()
            return nil
        }
        if (flags == .command && chars == "r") || event.keyCode == 96 { // Cmd+R or F5
            coordinator.refreshDiscovery(autoAttachIfAuthorized: false)
            coordinator.showBanner("已刷新窗口列表")
            return nil
        }
        if event.keyCode == 120 { // F2
            if let activeID = coordinator.activeWindowID {
                coordinator.activeSheet = .editAccount(windowID: activeID)
                return nil
            }
        }
        if flags == .command && event.keyCode == 126 { // Cmd + Up
            coordinator.moveActiveWindow(delta: -1)
            return nil
        }
        if flags == .command && event.keyCode == 125 { // Cmd + Down
            coordinator.moveActiveWindow(delta: 1)
            return nil
        }
        return event
    }
}
