import AppKit
import ApplicationServices
import CoreGraphics
import FocusWindowCore
import Foundation
import UniformTypeIdentifiers

public struct DiscoveredClientWindow {
    public let id: String
    public let kind: ClientKind
    public let pid: pid_t
    public let windowNumber: Int
    public let stableKey: String
    public let title: String
    public let unreadCount: Int
    public let axFrame: CGRect
    public let isMinimized: Bool
    public let element: AXUIElement
}

public enum AXEventKind: Sendable {
    case moved
    case resized
    case titleChanged
    case destroyed
    case miniaturized
    case deminiaturized
}

public struct SendableAXElement: @unchecked Sendable {
    public let value: AXUIElement

    public init(_ value: AXUIElement) {
        self.value = value
    }
}

private final class ObserverContext: @unchecked Sendable {
    let pid: pid_t
    let handler: @Sendable (pid_t, SendableAXElement, AXEventKind) -> Void

    init(pid: pid_t, handler: @escaping @Sendable (pid_t, SendableAXElement, AXEventKind) -> Void) {
        self.pid = pid
        self.handler = handler
    }
}

private func axObserverCallback(
    _ observer: AXObserver,
    _ element: AXUIElement,
    _ notification: CFString,
    _ refcon: UnsafeMutableRawPointer?
) {
    guard let refcon else { return }
    let context = Unmanaged<ObserverContext>.fromOpaque(refcon).takeUnretainedValue()
    let name = notification as String
    let event: AXEventKind
    switch name {
    case kAXMovedNotification:
        event = .moved
    case kAXResizedNotification:
        event = .resized
    case kAXTitleChangedNotification:
        event = .titleChanged
    case kAXUIElementDestroyedNotification:
        event = .destroyed
    case kAXWindowMiniaturizedNotification:
        event = .miniaturized
    case kAXWindowDeminiaturizedNotification:
        event = .deminiaturized
    default:
        return
    }
    context.handler(context.pid, SendableAXElement(element), event)
}

private final class ObserverEntry {
    let pid: pid_t
    let observer: AXObserver
    let appElement: AXUIElement
    let context: ObserverContext
    let notifications: [String]
    private var invalidated = false

    init(pid: pid_t, observer: AXObserver, appElement: AXUIElement, context: ObserverContext, notifications: [String]) {
        self.pid = pid
        self.observer = observer
        self.appElement = appElement
        self.context = context
        self.notifications = notifications
    }

    func invalidate() {
        guard !invalidated else { return }
        invalidated = true
        for name in notifications {
            AXObserverRemoveNotification(observer, appElement, name as CFString)
        }
        let source = AXObserverGetRunLoopSource(observer)
        CFRunLoopRemoveSource(CFRunLoopGetMain(), source, .defaultMode)
    }

    deinit {
        invalidate()
    }
}

private struct TrackedAXRecord {
    let element: AXUIElement
    let windowNumber: Int
}

@MainActor
public final class AccessibilityBridge {
    private var observers: [pid_t: ObserverEntry] = [:]
    private var trackedWindows: [pid_t: [TrackedAXRecord]] = [:]
    private var nextFallbackWindowNumber: Int = 100_000

    public init() {}

    // MARK: - 权限

    public static func isTrusted(prompt: Bool = false) -> Bool {
        let options = ["AXTrustedCheckOptionPrompt": prompt] as CFDictionary
        return AXIsProcessTrustedWithOptions(options)
    }

    public static func openAccessibilityPreferences() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(url)
        }
    }

    // MARK: - 窗口发现（仅辅助功能 + 窗口元数据，绝不截屏）

    public func discoverWindows() -> [DiscoveredClientWindow] {
        guard Self.isTrusted(prompt: false) else {
            return []
        }

        let cgMeta = collectCGWindowMetadata()
        let dockBadges = readDockBadges()
        var discovered: [DiscoveredClientWindow] = []
        var alivePIDs = Set<pid_t>()

        for app in NSWorkspace.shared.runningApplications {
            guard !app.isTerminated,
                  let bundleID = app.bundleIdentifier,
                  let kind = ClientKind.from(bundleIdentifier: bundleID) else {
                continue
            }
            let pid = app.processIdentifier
            alivePIDs.insert(pid)
            let appElement = AXUIElementCreateApplication(pid)
            let axWindows = copyAXWindows(for: appElement)

            for axWindow in axWindows {
                guard isEligibleMainWindow(axWindow, kind: kind) else {
                    continue
                }
                let title = copyStringAttribute(axWindow, kAXTitleAttribute) ?? ""
                let parsedUnread = TitleParser.parseTitle(kind: kind, title: title)
                let frame = copyFrame(of: axWindow) ?? .zero
                let minimized = copyBoolAttribute(axWindow, kAXMinimizedAttribute) ?? false

                // 若标题无法解析，做一次严格兜底：必须尺寸足够且角色为标准窗口，且非登录/辅助浮窗。
                let unreadFromTitle: Int
                if let parsed = parsedUnread {
                    unreadFromTitle = parsed
                } else if shouldAllowFallbackMainWindow(title: title, frame: frame, minimized: minimized) {
                    unreadFromTitle = 0
                } else {
                    continue
                }

                let winNumber = resolveWindowNumber(
                    pid: pid,
                    element: axWindow,
                    axFrame: frame,
                    cgMeta: cgMeta
                )
                let id = "\(kind.rawValue)-\(pid)-\(winNumber)"
                let stableKey = "\(kind.rawValue):pid:\(pid):win:\(winNumber)"
                discovered.append(
                    DiscoveredClientWindow(
                        id: id,
                        kind: kind,
                        pid: pid,
                        windowNumber: winNumber,
                        stableKey: stableKey,
                        title: title,
                        unreadCount: unreadFromTitle,
                        axFrame: frame,
                        isMinimized: minimized,
                        element: axWindow
                    )
                )
            }
        }

        // 清理已退出进程的追踪缓存。
        trackedWindows = trackedWindows.filter { alivePIDs.contains($0.key) }

        // 当某平台仅存在单个发现窗口且标题未携带未读数时，使用安全只读 Dock 角标做温和兜底。
        var kindCounts: [ClientKind: Int] = [:]
        for win in discovered {
            kindCounts[win.kind, default: 0] += 1
        }
        return discovered.map { win in
            if win.unreadCount == 0,
               kindCounts[win.kind] == 1,
               let dockCount = dockBadges[win.kind],
               dockCount > 0 {
                return DiscoveredClientWindow(
                    id: win.id,
                    kind: win.kind,
                    pid: win.pid,
                    windowNumber: win.windowNumber,
                    stableKey: win.stableKey,
                    title: win.title,
                    unreadCount: dockCount,
                    axFrame: win.axFrame,
                    isMinimized: win.isMinimized,
                    element: win.element
                )
            }
            return win
        }
    }

    // MARK: - AX 读写操作

    public func copyFrame(of element: AXUIElement) -> CGRect? {
        guard let pos = copyPointAttribute(element, kAXPositionAttribute),
              let size = copySizeAttribute(element, kAXSizeAttribute) else {
            return nil
        }
        return CGRect(origin: pos, size: size)
    }

    @discardableResult
    public func setFrame(_ frame: CGRect, of element: AXUIElement) -> Bool {
        let posOK = setPointAttribute(frame.origin, on: element, attribute: kAXPositionAttribute)
        let sizeOK = setSizeAttribute(frame.size, on: element, attribute: kAXSizeAttribute)
        return posOK || sizeOK
    }

    public func copyTitle(of element: AXUIElement) -> String? {
        copyStringAttribute(element, kAXTitleAttribute)
    }

    public func copyMinimized(of element: AXUIElement) -> Bool {
        copyBoolAttribute(element, kAXMinimizedAttribute) ?? false
    }

    @discardableResult
    public func setMinimized(_ minimized: Bool, of element: AXUIElement) -> Bool {
        let value: CFBoolean = minimized ? kCFBooleanTrue : kCFBooleanFalse
        return AXUIElementSetAttributeValue(element, kAXMinimizedAttribute as CFString, value) == .success
    }

    public func raiseAndActivate(element: AXUIElement, pid: pid_t) {
        if copyMinimized(of: element) {
            setMinimized(false, of: element)
        }
        if let app = NSRunningApplication(processIdentifier: pid) {
            if app.isHidden {
                app.unhide()
            }
            activateRunningApp(app)
        }
        AXUIElementPerformAction(element, kAXRaiseAction as CFString)
    }

    public func hideApplication(pid: pid_t) -> Bool {
        guard let app = NSRunningApplication(processIdentifier: pid), !app.isTerminated else {
            return false
        }
        return app.hide()
    }

    public func unhideApplication(pid: pid_t) {
        guard let app = NSRunningApplication(processIdentifier: pid), !app.isTerminated else {
            return
        }
        app.unhide()
    }

    public func elementsEqual(_ lhs: AXUIElement, _ rhs: AXUIElement) -> Bool {
        CFEqual(lhs, rhs)
    }

    // MARK: - AXObserver

    public func observe(
        pid: pid_t,
        handler: @escaping @Sendable (pid_t, SendableAXElement, AXEventKind) -> Void
    ) {
        guard observers[pid] == nil else { return }
        var rawObserver: AXObserver?
        let createErr = AXObserverCreate(pid, axObserverCallback, &rawObserver)
        guard createErr == .success, let observer = rawObserver else { return }

        let appElement = AXUIElementCreateApplication(pid)
        let context = ObserverContext(pid: pid, handler: handler)
        let refcon = Unmanaged.passUnretained(context).toOpaque()
        let notifications = [
            kAXMovedNotification,
            kAXResizedNotification,
            kAXTitleChangedNotification,
            kAXUIElementDestroyedNotification,
            kAXWindowMiniaturizedNotification,
            kAXWindowDeminiaturizedNotification
        ]

        for name in notifications {
            AXObserverAddNotification(observer, appElement, name as CFString, refcon)
        }
        let source = AXObserverGetRunLoopSource(observer)
        CFRunLoopAddSource(CFRunLoopGetMain(), source, .defaultMode)

        observers[pid] = ObserverEntry(
            pid: pid,
            observer: observer,
            appElement: appElement,
            context: context,
            notifications: notifications
        )
    }

    public func stopObserving(pid: pid_t) {
        guard let entry = observers.removeValue(forKey: pid) else { return }
        entry.invalidate()
    }

    public func stopAllObservers() {
        for entry in observers.values {
            entry.invalidate()
        }
        observers.removeAll()
    }

    // MARK: - 多开启动

    public func launchNewInstance(kind: ClientKind) -> Result<Void, Error> {
        let fm = FileManager.default
        var appURL: URL?
        for path in kind.defaultAppPaths where fm.fileExists(atPath: path) {
            appURL = URL(fileURLWithPath: path)
            break
        }

        if appURL == nil {
            let panel = NSOpenPanel()
            panel.title = "选择 \(kind.displayName) 应用 (.app)"
            panel.canChooseFiles = true
            panel.canChooseDirectories = false
            panel.allowsMultipleSelection = false
            panel.allowedContentTypes = [.applicationBundle]
            panel.directoryURL = URL(fileURLWithPath: "/Applications", isDirectory: true)
            if panel.runModal() == .OK {
                appURL = panel.url
            } else {
                return .success(())
            }
        }

        guard let targetURL = appURL else {
            return .success(())
        }

        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/open")
        process.arguments = ["-n", "-a", targetURL.path]
        do {
            try process.run()
            return .success(())
        } catch {
            return .failure(error)
        }
    }

    // MARK: - 内部辅助

    private func activateRunningApp(_ app: NSRunningApplication) {
        if #available(macOS 14.0, *) {
            app.activate()
        } else {
            app.activate(options: [.activateIgnoringOtherApps])
        }
    }

    private func isEligibleMainWindow(_ element: AXUIElement, kind: ClientKind) -> Bool {
        let role = copyStringAttribute(element, kAXRoleAttribute)
        guard role == kAXWindowRole else {
            return false
        }
        let subrole = copyStringAttribute(element, kAXSubroleAttribute)
        if let subrole, subrole != kAXStandardWindowSubrole {
            return false
        }
        let minimized = copyBoolAttribute(element, kAXMinimizedAttribute) ?? false
        if !minimized, let size = copySizeAttribute(element, kAXSizeAttribute) {
            if size.width < SnapGeometry.minClientWidth || size.height < SnapGeometry.minWindowHeight {
                return false
            }
        }
        let title = copyStringAttribute(element, kAXTitleAttribute) ?? ""
        if TitleParser.parseTitle(kind: kind, title: title) != nil {
            return true
        }
        // macOS 微信/QQ 主窗口标题在部分语言下可能为空串，允许最小尺寸合格的标准窗进入二次判断。
        return title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private func shouldAllowFallbackMainWindow(title: String, frame: CGRect, minimized: Bool) -> Bool {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.isEmpty else {
            return false
        }
        if minimized {
            return true
        }
        return frame.width >= SnapGeometry.minClientWidth && frame.height >= SnapGeometry.minWindowHeight
    }

    private func copyAXWindows(for appElement: AXUIElement) -> [AXUIElement] {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(appElement, kAXWindowsAttribute as CFString, &ref) == .success,
              let rawArray = ref as? [AnyObject] else {
            return []
        }
        var result: [AXUIElement] = []
        result.reserveCapacity(rawArray.count)
        for item in rawArray {
            if CFGetTypeID(item) == AXUIElementGetTypeID() {
                result.append(item as! AXUIElement)
            }
        }
        return result
    }

    private func copyStringAttribute(_ element: AXUIElement, _ attribute: String) -> String? {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute as CFString, &ref) == .success else {
            return nil
        }
        return ref as? String
    }

    private func copyBoolAttribute(_ element: AXUIElement, _ attribute: String) -> Bool? {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute as CFString, &ref) == .success,
              let number = ref as? NSNumber else {
            return nil
        }
        return number.boolValue
    }

    private func copyPointAttribute(_ element: AXUIElement, _ attribute: String) -> CGPoint? {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute as CFString, &ref) == .success,
              let value = ref,
              CFGetTypeID(value) == AXValueGetTypeID() else {
            return nil
        }
        var point = CGPoint.zero
        let axValue = value as! AXValue
        guard AXValueGetValue(axValue, .cgPoint, &point) else {
            return nil
        }
        return point
    }

    private func copySizeAttribute(_ element: AXUIElement, _ attribute: String) -> CGSize? {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute as CFString, &ref) == .success,
              let value = ref,
              CFGetTypeID(value) == AXValueGetTypeID() else {
            return nil
        }
        var size = CGSize.zero
        let axValue = value as! AXValue
        guard AXValueGetValue(axValue, .cgSize, &size) else {
            return nil
        }
        return size
    }

    private func setPointAttribute(_ point: CGPoint, on element: AXUIElement, attribute: String) -> Bool {
        var mutable = point
        guard let axValue = AXValueCreate(.cgPoint, &mutable) else {
            return false
        }
        return AXUIElementSetAttributeValue(element, attribute as CFString, axValue) == .success
    }

    private func setSizeAttribute(_ size: CGSize, on element: AXUIElement, attribute: String) -> Bool {
        var mutable = size
        guard let axValue = AXValueCreate(.cgSize, &mutable) else {
            return false
        }
        return AXUIElementSetAttributeValue(element, attribute as CFString, axValue) == .success
    }

    private struct CGWindowMeta {
        let pid: pid_t
        let windowNumber: Int
        let bounds: CGRect
    }

    /// 仅读取公开的 PID / WindowNumber / Bounds 元数据，绝不读取窗口标题像素或触发屏幕录制权限。
    private func collectCGWindowMetadata() -> [CGWindowMeta] {
        guard let list = CGWindowListCopyWindowInfo([.excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] else {
            return []
        }
        var result: [CGWindowMeta] = []
        for entry in list {
            guard let layer = entry[kCGWindowLayer as String] as? Int, layer == 0,
                  let pidNum = entry[kCGWindowOwnerPID as String] as? NSNumber,
                  let winNum = entry[kCGWindowNumber as String] as? Int,
                  let boundsDict = entry[kCGWindowBounds as String] as? NSDictionary,
                  let bounds = CGRect(dictionaryRepresentation: boundsDict as CFDictionary) else {
                continue
            }
            result.append(CGWindowMeta(pid: pidNum.int32Value, windowNumber: winNum, bounds: bounds))
        }
        return result
    }

    private func resolveWindowNumber(
        pid: pid_t,
        element: AXUIElement,
        axFrame: CGRect,
        cgMeta: [CGWindowMeta]
    ) -> Int {
        if let existing = trackedWindows[pid]?.first(where: { CFEqual($0.element, element) }) {
            return existing.windowNumber
        }
        if let match = cgMeta.first(where: { $0.pid == pid && SnapGeometry.approxEqual($0.bounds, axFrame, tolerance: 4.0) }) {
            trackedWindows[pid, default: []].append(TrackedAXRecord(element: element, windowNumber: match.windowNumber))
            return match.windowNumber
        }
        let fallback = nextFallbackWindowNumber
        nextFallbackWindowNumber += 1
        trackedWindows[pid, default: []].append(TrackedAXRecord(element: element, windowNumber: fallback))
        return fallback
    }

    /// 安全只读读取 Dock 图标的 `AXStatusLabel`，失败静默降级返回空字典。
    private func readDockBadges() -> [ClientKind: Int] {
        guard let dockApp = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.dock").first else {
            return [:]
        }
        let dockElement = AXUIElementCreateApplication(dockApp.processIdentifier)
        var childrenRef: CFTypeRef?
        guard AXUIElementCopyAttributeValue(dockElement, kAXChildrenAttribute as CFString, &childrenRef) == .success,
              let children = childrenRef as? [AnyObject] else {
            return [:]
        }

        var result: [ClientKind: Int] = [:]
        for child in children where CFGetTypeID(child) == AXUIElementGetTypeID() {
            let childEl = child as! AXUIElement
            guard copyStringAttribute(childEl, kAXRoleAttribute) == kAXListRole else { continue }
            var itemsRef: CFTypeRef?
            guard AXUIElementCopyAttributeValue(childEl, kAXChildrenAttribute as CFString, &itemsRef) == .success,
                  let items = itemsRef as? [AnyObject] else {
                continue
            }
            for item in items where CFGetTypeID(item) == AXUIElementGetTypeID() {
                let itemEl = item as! AXUIElement
                guard let title = copyStringAttribute(itemEl, kAXTitleAttribute) else { continue }
                let lower = title.lowercased()
                let matchedKind: ClientKind?
                if lower == "wechat" || lower == "weixin" || title == "微信" {
                    matchedKind = .wechat
                } else if lower == "qq" {
                    matchedKind = .qq
                } else {
                    matchedKind = nil
                }
                guard let kind = matchedKind else { continue }
                let badgeLabel = copyStringAttribute(itemEl, "AXStatusLabel")
                let count = TitleParser.parseDockBadge(badgeLabel)
                if count > 0 {
                    result[kind] = max(result[kind] ?? 0, count)
                }
            }
        }
        return result
    }
}
