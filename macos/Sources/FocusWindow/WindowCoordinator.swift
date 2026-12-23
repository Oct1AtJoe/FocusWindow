import AppKit
import ApplicationServices
import CoreGraphics
import FocusWindowCore
import Foundation
import ServiceManagement

public enum ActiveSheet: Identifiable, Equatable {
    case addAccount
    case editAccount(windowID: String)
    case settings
    case manageWindows
    case shortcuts
    case confirmQuit

    public var id: String {
        switch self {
        case .addAccount: return "addAccount"
        case .editAccount(let wid): return "editAccount-\(wid)"
        case .settings: return "settings"
        case .manageWindows: return "manageWindows"
        case .shortcuts: return "shortcuts"
        case .confirmQuit: return "confirmQuit"
        }
    }
}

@MainActor
public final class WindowCoordinator: ObservableObject {
    @Published public var isAccessibilityTrusted: Bool
    @Published public var windows: [ManagedWindow] = []
    @Published public var activeWindowID: String?
    @Published public var collapsed: Bool
    @Published public var onlyUnread: Bool = false
    @Published public var theme: ThemeMode
    @Published public var autoStartEnabled: Bool = false
    @Published public var autoAttachAuthorized: Bool
    @Published public var statusBanner: String?
    @Published public var activeSheet: ActiveSheet?
    @Published public var systemIsDark: Bool

    public var onUnreadSummaryChanged: ((Int, Int) -> Void)?
    public var onRailFrameRequested: ((CGRect, Bool) -> Void)?
    public var onRequestQuitConfirmed: (() -> Void)?
    public var onOrderRailFront: (() -> Void)?

    private let bridge: AccessibilityBridge
    private let settingsStore: SettingsStore
    private var settings: AppSettings
    private var axElements: [String: AXUIElement] = [:]
    private var hiddenPIDsByHost: Set<pid_t> = []
    private var minimizedWindowIDsByHost: Set<String> = []
    private var syncGuard = SyncGuard()
    private var pollTimer: Timer?
    private var bannerClearTask: Task<Void, Never>?
    private var isApplyingRailFrameProgrammatically = false
    private var workspaceObservers: [NSObjectProtocol] = []

    public init(
        bridge: AccessibilityBridge? = nil,
        settingsStore: SettingsStore = SettingsStore()
    ) {
        self.bridge = bridge ?? AccessibilityBridge()
        self.settingsStore = settingsStore
        let loaded = settingsStore.load()
        self.settings = loaded
        self.collapsed = loaded.collapsed
        self.theme = loaded.theme
        self.autoAttachAuthorized = loaded.autoAttachAuthorized ?? false
        self.isAccessibilityTrusted = AccessibilityBridge.isTrusted(prompt: false)
        self.systemIsDark = Self.detectSystemDarkAppearance()
        self.autoStartEnabled = Self.queryLoginItemEnabled()
    }

    public var palette: OrbitPalette {
        OrbitPalette.resolved(theme: theme, systemIsDark: systemIsDark)
    }

    public var visibleWindows: [ManagedWindow] {
        if onlyUnread {
            return windows.filter { $0.hasUnread }
        }
        return windows
    }

    public var totalUnreadCount: Int {
        UnreadRouter.totalUnread(in: windows)
    }

    public var unreadWindowCount: Int {
        UnreadRouter.unreadWindowCount(in: windows)
    }

    public var activeWindow: ManagedWindow? {
        guard let activeWindowID else { return nil }
        return windows.first(where: { $0.id == activeWindowID })
    }

    // MARK: - 生命周期

    public func start() {
        registerWorkspaceObservers()
        refreshDiscovery(autoAttachIfAuthorized: autoAttachAuthorized)
        pollTimer?.invalidate()
        pollTimer = Timer.scheduledTimer(withTimeInterval: 1.8, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.refreshDiscovery(autoAttachIfAuthorized: false)
            }
        }
    }

    public func stop() {
        pollTimer?.invalidate()
        pollTimer = nil
        bannerClearTask?.cancel()
        for token in workspaceObservers {
            NSWorkspace.shared.notificationCenter.removeObserver(token)
        }
        workspaceObservers.removeAll()
    }

    public func refreshSystemAppearance() {
        systemIsDark = Self.detectSystemDarkAppearance()
    }

    public func requestAccessibilityPermission() {
        isAccessibilityTrusted = AccessibilityBridge.isTrusted(prompt: true)
        if !isAccessibilityTrusted {
            AccessibilityBridge.openAccessibilityPreferences()
        } else {
            refreshDiscovery(autoAttachIfAuthorized: false)
        }
    }

    public func recheckAccessibilityPermission() {
        isAccessibilityTrusted = AccessibilityBridge.isTrusted(prompt: false)
        if isAccessibilityTrusted {
            showBanner("已获得辅助功能权限")
            refreshDiscovery(autoAttachIfAuthorized: false)
        } else {
            showBanner("尚未授予辅助功能权限，请在系统设置中勾选 Focus Window")
        }
    }

    // MARK: - 发现与同步

    public func refreshDiscovery(autoAttachIfAuthorized: Bool = false) {
        let trusted = AccessibilityBridge.isTrusted(prompt: false)
        if trusted != isAccessibilityTrusted {
            isAccessibilityTrusted = trusted
        }
        guard trusted else {
            notifyUnreadSummary()
            return
        }

        let discovered = bridge.discoverWindows()
        let discoveredIDs = Set(discovered.map(\.id))

        // 移除已关闭窗口的记录与不再需要的观察者。
        let removed = windows.filter { !discoveredIDs.contains($0.id) }
        for item in removed {
            axElements.removeValue(forKey: item.id)
            syncGuard.clear(windowID: item.id)
            minimizedWindowIDsByHost.remove(item.id)
        }
        var merged = windows.filter { discoveredIDs.contains($0.id) }

        for found in discovered {
            axElements[found.id] = found.element
            if let idx = merged.firstIndex(where: { $0.id == found.id }) {
                merged[idx].title = found.title
                merged[idx].unreadCount = found.unreadCount
                merged[idx].isMinimized = found.isMinimized
            } else {
                let assignedNumber = SettingsStore.nextFreeNumber(usedNumbers: merged.map(\.number))
                let savedNote = settings.note(forKey: found.stableKey) ?? ""
                let profile = settings.profile(forKey: found.stableKey)
                let newWindow = ManagedWindow(
                    id: found.id,
                    kind: found.kind,
                    pid: found.pid,
                    windowNumber: found.windowNumber,
                    stableKey: found.stableKey,
                    title: found.title,
                    number: assignedNumber,
                    note: savedNote,
                    tone: profile?.tone,
                    badgeMode: profile?.resolvedMode() ?? .account,
                    avatarPath: profile?.avatarPath,
                    unreadCount: found.unreadCount,
                    isDocked: false,
                    isMinimized: found.isMinimized,
                    isHiddenByHost: false,
                    lastError: nil
                )
                merged.append(newWindow)
            }
        }

        // 若是首次启动空列表，按历史顺序排序一次；已有顺序则维持用户拖拽后的顺序。
        if windows.isEmpty && !merged.isEmpty {
            merged.sort { lhs, rhs in
                let r1 = settings.rank(forKey: lhs.stableKey)
                let r2 = settings.rank(forKey: rhs.stableKey)
                if r1 != r2 { return r1 < r2 }
                return lhs.number < rhs.number
            }
        }

        windows = merged

        // 清理没有已接入窗口的 PID 观察者。
        let dockedPIDs = Set(windows.filter(\.isDocked).map(\.pid))
        for item in removed where !dockedPIDs.contains(item.pid) {
            bridge.stopObserving(pid: item.pid)
        }

        if let activeID = activeWindowID, !windows.contains(where: { $0.id == activeID }) {
            activeWindowID = windows.first(where: \.isDocked)?.id ?? windows.first?.id
            if let nextID = activeWindowID, windows.first(where: { $0.id == nextID })?.isDocked == true {
                snapRailToClient(windowID: nextID)
            }
        } else if activeWindowID == nil {
            activeWindowID = windows.first(where: \.isDocked)?.id ?? windows.first?.id
        }

        if autoAttachIfAuthorized {
            dockAllWindows()
        }

        notifyUnreadSummary()
    }

    // MARK: - 接入 / 弹出 / 切换 / 定位

    public func selectOrDockWindow(id: String) {
        guard let idx = windows.firstIndex(where: { $0.id == id }) else { return }
        if !windows[idx].isDocked {
            dockWindow(id: id)
        } else {
            activateDockedWindow(id: id)
        }
    }

    public func dockWindow(id: String) {
        guard let idx = windows.firstIndex(where: { $0.id == id }) else { return }
        guard axElements[id] != nil else {
            windows[idx].lastError = "目标窗口已失效，请刷新窗口列表。"
            showBanner(windows[idx].lastError ?? "")
            return
        }
        windows[idx].isDocked = true
        windows[idx].lastError = nil
        let pid = windows[idx].pid
        ensureObserving(pid: pid)
        saveSettingsSnapshot()
        activateDockedWindow(id: id)
        notifyUnreadSummary()
    }

    public func dockAllWindows() {
        let undocked = windows.filter { !$0.isDocked }
        guard !undocked.isEmpty else { return }
        for item in undocked {
            if let idx = windows.firstIndex(where: { $0.id == item.id }), axElements[item.id] != nil {
                windows[idx].isDocked = true
                windows[idx].lastError = nil
                ensureObserving(pid: windows[idx].pid)
            }
        }
        let targetID = activeWindowID.flatMap { id in windows.first(where: { $0.id == id && $0.isDocked })?.id }
            ?? windows.first(where: \.isDocked)?.id
        if let targetID {
            activateDockedWindow(id: targetID)
        }
        saveSettingsSnapshot()
        notifyUnreadSummary()
    }

    public func detachWindow(id: String) {
        guard let idx = windows.firstIndex(where: { $0.id == id }) else { return }
        let pid = windows[idx].pid
        restoreSingleWindowVisibility(id: id, pid: pid)
        windows[idx].isDocked = false
        windows[idx].isHiddenByHost = false
        windows[idx].lastError = nil
        syncGuard.clear(windowID: id)

        if !windows.contains(where: { $0.isDocked && $0.pid == pid }) {
            bridge.stopObserving(pid: pid)
        }

        if activeWindowID == id {
            activeWindowID = windows.first(where: \.isDocked)?.id
            if let nextID = activeWindowID {
                activateDockedWindow(id: nextID)
            }
        }
        saveSettingsSnapshot()
        notifyUnreadSummary()
    }

    public func locateWindow(id: String) {
        guard let win = windows.first(where: { $0.id == id }),
              let element = axElements[id] else {
            showBanner("未找到对应窗口")
            return
        }
        bridge.raiseAndActivate(element: element, pid: win.pid)
    }

    public func activateDockedWindow(id: String) {
        guard let targetIdx = windows.firstIndex(where: { $0.id == id }),
              windows[targetIdx].isDocked,
              let targetElement = axElements[id] else {
            return
        }
        let targetPID = windows[targetIdx].pid
        activeWindowID = id

        // 先恢复目标窗口可见性。
        restoreSingleWindowVisibility(id: id, pid: targetPID)
        windows[targetIdx].isHiddenByHost = false
        windows[targetIdx].isMinimized = false

        // 隐藏其他已接入的非当前窗口（不同 PID 用 app.hide()，同 PID 用最小化避免误隐藏当前窗）。
        for idx in windows.indices where windows[idx].isDocked && windows[idx].id != id {
            let otherID = windows[idx].id
            let otherPID = windows[idx].pid
            if otherPID != targetPID {
                if bridge.hideApplication(pid: otherPID) {
                    hiddenPIDsByHost.insert(otherPID)
                    windows[idx].isHiddenByHost = true
                }
            } else if let otherEl = axElements[otherID] {
                if bridge.setMinimized(true, of: otherEl) {
                    minimizedWindowIDsByHost.insert(otherID)
                    windows[idx].isHiddenByHost = true
                    windows[idx].isMinimized = true
                }
            }
        }

        bridge.raiseAndActivate(element: targetElement, pid: targetPID)
        snapRailToClient(windowID: id)
        onOrderRailFront?()
    }

    // MARK: - 贴边吸附与双向同步

    public func snapRailToClient(windowID: String) {
        guard let element = axElements[windowID],
              let clientAXFrame = bridge.copyFrame(of: element) else {
            return
        }
        let primaryH = Self.primaryScreenHeight()
        let screenVisibleAX = Self.visibleAXFrame(containingAXRect: clientAXFrame, primaryHeight: primaryH)
        let railW = OrbitMetrics.railWidth(collapsed: collapsed)
        let placement = SnapGeometry.railFrameForClient(
            clientAXFrame: clientAXFrame,
            railWidth: railW,
            screenVisibleAXFrame: screenVisibleAX
        )

        if let adjustedClient = placement.adjustedClientAXFrame {
            syncGuard.recordProgrammaticUpdate(
                windowID: windowID,
                targetFrame: adjustedClient,
                now: ProcessInfo.processInfo.systemUptime
            )
            bridge.setFrame(adjustedClient, of: element)
        }

        let railAppKit = SnapGeometry.axToAppKit(placement.railAXFrame, primaryScreenHeight: primaryH)
        applyRailWindowFrame(railAppKit, animate: false)
    }

    public func handleRailWindowFrameChanged(railAppKitFrame: CGRect) {
        guard !isApplyingRailFrameProgrammatically else { return }
        guard let activeID = activeWindowID,
              let win = windows.first(where: { $0.id == activeID && $0.isDocked }),
              let element = axElements[activeID],
              !win.isMinimized else {
            persistRailFrame(railAppKitFrame)
            return
        }

        let primaryH = Self.primaryScreenHeight()
        let railAX = SnapGeometry.appKitToAX(railAppKitFrame, primaryScreenHeight: primaryH)
        let currentClientSize = bridge.copyFrame(of: element)?.size ?? CGSize(width: 900, height: railAX.height)
        let screenVisibleAX = Self.visibleAXFrame(containingAXRect: railAX, primaryHeight: primaryH)
        let coupled = SnapGeometry.clientFrameForRail(
            railAXFrame: railAX,
            currentClientSize: currentClientSize,
            screenVisibleAXFrame: screenVisibleAX
        )

        syncGuard.recordProgrammaticUpdate(
            windowID: activeID,
            targetFrame: coupled.clientAXFrame,
            now: ProcessInfo.processInfo.systemUptime
        )
        bridge.setFrame(coupled.clientAXFrame, of: element)

        let clampedRailAppKit = SnapGeometry.axToAppKit(coupled.railAXFrame, primaryScreenHeight: primaryH)
        if !SnapGeometry.approxEqual(clampedRailAppKit, railAppKitFrame, tolerance: 1.5) {
            applyRailWindowFrame(clampedRailAppKit, animate: false)
        }
        persistRailFrame(clampedRailAppKit)
    }

    public func toggleCollapsed() {
        collapsed.toggle()
        settings.collapsed = collapsed
        saveSettingsSnapshot()

        if let activeID = activeWindowID,
           windows.first(where: { $0.id == activeID && $0.isDocked }) != nil {
            snapRailToClient(windowID: activeID)
        } else {
            let currentRect = savedRailAppKitFrame()
            let newW = OrbitMetrics.railWidth(collapsed: collapsed)
            let updated = CGRect(x: currentRect.minX, y: currentRect.minY, width: newW, height: currentRect.height)
            applyRailWindowFrame(updated, animate: false)
            persistRailFrame(updated)
        }
    }

    public func handleScreenParametersChanged(currentRailAppKitFrame: CGRect) {
        let primaryH = Self.primaryScreenHeight()
        if let activeID = activeWindowID,
           windows.first(where: { $0.id == activeID && $0.isDocked }) != nil {
            snapRailToClient(windowID: activeID)
            return
        }
        let railAX = SnapGeometry.appKitToAX(currentRailAppKitFrame, primaryScreenHeight: primaryH)
        let screenVisibleAX = Self.visibleAXFrame(containingAXRect: railAX, primaryHeight: primaryH)
        let clampedAX = SnapGeometry.clampToScreen(railAX, screenVisibleAXFrame: screenVisibleAX)
        let clampedAppKit = SnapGeometry.axToAppKit(clampedAX, primaryScreenHeight: primaryH)
        applyRailWindowFrame(clampedAppKit, animate: false)
    }

    public func initialRailAppKitFrame() -> CGRect {
        let primaryH = Self.primaryScreenHeight()
        let saved = savedRailAppKitFrame()
        let ax = SnapGeometry.appKitToAX(saved, primaryScreenHeight: primaryH)
        let screenVisibleAX = Self.visibleAXFrame(containingAXRect: ax, primaryHeight: primaryH)
        let clampedAX = SnapGeometry.clampToScreen(ax, screenVisibleAXFrame: screenVisibleAX)
        return SnapGeometry.axToAppKit(clampedAX, primaryScreenHeight: primaryH)
    }

    // MARK: - 未读筛选与路由

    public func toggleOnlyUnread() {
        onlyUnread.toggle()
    }

    public func jumpToNextUnread() {
        guard let target = UnreadRouter.nextUnreadTarget(in: windows, currentWindowID: activeWindowID) else {
            showBanner("暂无未读消息")
            return
        }
        activateDockedWindow(id: target.id)
    }

    public func openPrimaryUnread() {
        guard let target = UnreadRouter.primaryUnreadTarget(in: windows) else {
            showBanner("暂无未读消息")
            return
        }
        activateDockedWindow(id: target.id)
    }

    // MARK: - 排序、备注与标识

    public func moveWindow(fromID sourceID: String, toID targetID: String) {
        guard !onlyUnread else { return }
        guard sourceID != targetID,
              let fromIndex = windows.firstIndex(where: { $0.id == sourceID }),
              let toIndex = windows.firstIndex(where: { $0.id == targetID }) else {
            return
        }
        let item = windows.remove(at: fromIndex)
        windows.insert(item, at: toIndex)
        saveSettingsSnapshot()
    }

    public func moveActiveWindow(delta: Int) {
        guard !onlyUnread,
              let activeID = activeWindowID,
              let idx = windows.firstIndex(where: { $0.id == activeID }) else {
            return
        }
        let target = idx + delta
        guard target >= 0 && target < windows.count else { return }
        let item = windows.remove(at: idx)
        windows.insert(item, at: target)
        saveSettingsSnapshot()
    }

    public func pinWindowFirst(id: String) {
        guard let idx = windows.firstIndex(where: { $0.id == id }), idx > 0 else { return }
        let item = windows.remove(at: idx)
        windows.insert(item, at: 0)
        saveSettingsSnapshot()
    }

    public func updateAccountAppearance(
        windowID: String,
        note: String,
        tone: Int,
        badgeMode: BadgeMode,
        avatarPath: String?
    ) -> Result<Void, Error> {
        guard let idx = windows.firstIndex(where: { $0.id == windowID }) else {
            return .success(())
        }
        let validatedNote: String
        do {
            validatedNote = try NoteValidator.validate(original: windows[idx].note, candidate: note)
        } catch {
            return .failure(error)
        }

        let normalizedTone = ((tone % ManagedWindow.tonePaletteCount) + ManagedWindow.tonePaletteCount) % ManagedWindow.tonePaletteCount
        windows[idx].note = validatedNote
        windows[idx].tone = normalizedTone
        windows[idx].badgeMode = badgeMode
        windows[idx].avatarPath = avatarPath

        let key = windows[idx].stableKey
        settings.setNote(validatedNote, forKey: key)
        settings.setProfile(
            AccountProfile(
                tone: normalizedTone,
                showName: badgeMode == .initial,
                mode: badgeMode,
                avatarPath: avatarPath
            ),
            forKey: key
        )
        saveSettingsSnapshot()
        return .success(())
    }

    public func resetAccountNoteToDefault(windowID: String) {
        guard let idx = windows.firstIndex(where: { $0.id == windowID }) else { return }
        windows[idx].note = ""
        settings.setNote("", forKey: windows[idx].stableKey)
        saveSettingsSnapshot()
    }

    // MARK: - 主题、启动与设置

    public func setTheme(_ newTheme: ThemeMode) {
        theme = newTheme
        settings.theme = newTheme
        saveSettingsSnapshot()
    }

    public func setAutoAttachAuthorized(_ enabled: Bool) {
        autoAttachAuthorized = enabled
        settings.autoAttachAuthorized = enabled
        saveSettingsSnapshot()
    }

    public func toggleAutoStart() {
        let service = SMAppService.mainApp
        do {
            if autoStartEnabled {
                try service.unregister()
                autoStartEnabled = false
                showBanner("已关闭开机自动启动")
            } else {
                try service.register()
                autoStartEnabled = true
                showBanner("已开启开机自动启动")
            }
        } catch {
            autoStartEnabled = Self.queryLoginItemEnabled()
            showBanner("开机自启设置失败（需在打包后的 .app 中使用）：\(error.localizedDescription)")
        }
    }

    public func launchClient(kind: ClientKind) {
        switch bridge.launchNewInstance(kind: kind) {
        case .success:
            showBanner("正在启动新的 \(kind.displayName) 实例…")
            Task { @MainActor [weak self] in
                try? await Task.sleep(nanoseconds: 1_500_000_000)
                self?.refreshDiscovery(autoAttachIfAuthorized: false)
            }
        case .failure(let error):
            showBanner("启动 \(kind.displayName) 失败：\(error.localizedDescription)")
        }
    }

    // MARK: - 退出前强制恢复全部窗口

    public func restoreAllManagedWindowsOnExit() {
        stop()
        bridge.stopAllObservers()

        for pid in hiddenPIDsByHost {
            bridge.unhideApplication(pid: pid)
        }
        hiddenPIDsByHost.removeAll()

        for id in minimizedWindowIDsByHost {
            if let el = axElements[id] {
                bridge.setMinimized(false, of: el)
            }
        }
        minimizedWindowIDsByHost.removeAll()

        for idx in windows.indices {
            if windows[idx].isHiddenByHost {
                bridge.unhideApplication(pid: windows[idx].pid)
                windows[idx].isHiddenByHost = false
            }
        }
        saveSettingsSnapshot()
    }

    public func requestQuitWithConfirmation() {
        activeSheet = .confirmQuit
    }

    public func confirmQuitNow() {
        activeSheet = nil
        onRequestQuitConfirmed?()
    }

    // MARK: - 内部回调与辅助

    private func ensureObserving(pid: pid_t) {
        bridge.observe(pid: pid) { [weak self] eventPID, wrappedElement, kind in
            DispatchQueue.main.async {
                Task { @MainActor [weak self] in
                    self?.handleAXEvent(pid: eventPID, element: wrappedElement.value, kind: kind)
                }
            }
        }
    }

    private func handleAXEvent(pid: pid_t, element: AXUIElement, kind: AXEventKind) {
        guard let matchedID = windows.first(where: { win in
            win.pid == pid && axElements[win.id].map({ bridge.elementsEqual($0, element) }) == true
        })?.id else {
            if kind == .destroyed {
                refreshDiscovery(autoAttachIfAuthorized: false)
            }
            return
        }

        switch kind {
        case .moved, .resized:
            guard matchedID == activeWindowID,
                  let observed = bridge.copyFrame(of: element) else {
                return
            }
            if syncGuard.shouldIgnoreExternalEvent(
                windowID: matchedID,
                observedFrame: observed,
                now: ProcessInfo.processInfo.systemUptime
            ) {
                return
            }
            snapRailToClient(windowID: matchedID)

        case .titleChanged:
            if let idx = windows.firstIndex(where: { $0.id == matchedID }),
               let title = bridge.copyTitle(of: element) {
                windows[idx].title = title
                if let unread = TitleParser.parseTitle(kind: windows[idx].kind, title: title) {
                    windows[idx].unreadCount = unread
                }
                notifyUnreadSummary()
            }

        case .destroyed:
            refreshDiscovery(autoAttachIfAuthorized: false)

        case .miniaturized:
            if let idx = windows.firstIndex(where: { $0.id == matchedID }) {
                windows[idx].isMinimized = true
            }

        case .deminiaturized:
            if let idx = windows.firstIndex(where: { $0.id == matchedID }) {
                windows[idx].isMinimized = false
                if matchedID == activeWindowID {
                    snapRailToClient(windowID: matchedID)
                    onOrderRailFront?()
                }
            }
        }
    }

    private func restoreSingleWindowVisibility(id: String, pid: pid_t) {
        if hiddenPIDsByHost.remove(pid) != nil {
            bridge.unhideApplication(pid: pid)
        }
        if minimizedWindowIDsByHost.remove(id) != nil, let el = axElements[id] {
            bridge.setMinimized(false, of: el)
        }
    }

    private func registerWorkspaceObservers() {
        let nc = NSWorkspace.shared.notificationCenter
        let activateToken = nc.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification,
            object: nil,
            queue: .main
        ) { [weak self] notification in
            guard let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication else {
                return
            }
            let activatedPID = app.processIdentifier
            Task { @MainActor [weak self] in
                guard let self,
                      let activeID = self.activeWindowID,
                      let activeWin = self.windows.first(where: { $0.id == activeID && $0.isDocked }),
                      activeWin.pid == activatedPID else {
                    return
                }
                self.snapRailToClient(windowID: activeID)
                self.onOrderRailFront?()
            }
        }
        workspaceObservers.append(activateToken)
    }

    private func applyRailWindowFrame(_ appKitFrame: CGRect, animate: Bool) {
        isApplyingRailFrameProgrammatically = true
        onRailFrameRequested?(appKitFrame, animate)
        isApplyingRailFrameProgrammatically = false
    }

    private func persistRailFrame(_ appKitFrame: CGRect) {
        settings.window = [
            Int(appKitFrame.origin.x.rounded()),
            Int(appKitFrame.origin.y.rounded()),
            Int(appKitFrame.size.width.rounded()),
            Int(appKitFrame.size.height.rounded())
        ]
        saveSettingsSnapshot()
    }

    private func savedRailAppKitFrame() -> CGRect {
        let width = OrbitMetrics.railWidth(collapsed: collapsed)
        if let rect = settings.window, rect.count == 4 {
            let h = max(OrbitMetrics.minRailHeight, CGFloat(rect[3]))
            return CGRect(x: CGFloat(rect[0]), y: CGFloat(rect[1]), width: width, height: h)
        }
        let visible = NSScreen.main?.visibleFrame ?? CGRect(x: 100, y: 100, width: 1280, height: 800)
        let height = min(720, max(OrbitMetrics.minRailHeight, visible.height - 120))
        let y = visible.minY + (visible.height - height) / 2
        return CGRect(x: visible.minX + 24, y: y, width: width, height: height)
    }

    private func saveSettingsSnapshot() {
        settings.theme = theme
        settings.collapsed = collapsed
        settings.autoAttachAuthorized = autoAttachAuthorized
        settings.rememberOrder(windows: windows)
        try? settingsStore.save(settings)
    }

    private func notifyUnreadSummary() {
        onUnreadSummaryChanged?(totalUnreadCount, unreadWindowCount)
    }

    public func showBanner(_ text: String) {
        statusBanner = text
        bannerClearTask?.cancel()
        bannerClearTask = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: 3_000_000_000)
            guard !Task.isCancelled else { return }
            self?.statusBanner = nil
        }
    }

    private static func primaryScreenHeight() -> CGFloat {
        NSScreen.screens.first?.frame.height ?? NSScreen.main?.frame.height ?? 900
    }

    private static func visibleAXFrame(containingAXRect axRect: CGRect, primaryHeight: CGFloat) -> CGRect {
        let center = CGPoint(x: axRect.midX, y: axRect.midY)
        for screen in NSScreen.screens {
            let visibleAX = SnapGeometry.appKitToAX(screen.visibleFrame, primaryScreenHeight: primaryHeight)
            if visibleAX.contains(center) {
                return visibleAX
            }
        }
        let fallback = NSScreen.main?.visibleFrame ?? CGRect(x: 0, y: 0, width: 1440, height: 900)
        return SnapGeometry.appKitToAX(fallback, primaryScreenHeight: primaryHeight)
    }

    private static func detectSystemDarkAppearance() -> Bool {
        guard let app = NSApp else { return false }
        return app.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
    }

    private static func queryLoginItemEnabled() -> Bool {
        SMAppService.mainApp.status == .enabled
    }
}
