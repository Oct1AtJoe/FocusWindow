import AppKit
import FocusWindowCore

@MainActor
public final class StatusBarController: NSObject, NSMenuDelegate {
    private let statusItem: NSStatusItem
    private let coordinator: WindowCoordinator
    private let onRestoreWindow: () -> Void
    private let menu = NSMenu()
    private var unreadTotal: Int = 0
    private var unreadWindows: Int = 0

    public init(coordinator: WindowCoordinator, onRestoreWindow: @escaping () -> Void) {
        self.coordinator = coordinator
        self.onRestoreWindow = onRestoreWindow
        self.statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        super.init()

        if let button = statusItem.button {
            button.image = Self.makeTemplateIcon()
            button.imagePosition = .imageLeading
            button.toolTip = "Focus Window"
        }
        menu.delegate = self
        statusItem.menu = menu
        rebuildMenu()
    }

    public func menuNeedsUpdate(_ menu: NSMenu) {
        rebuildMenu()
    }

    public func updateUnread(total: Int, windows: Int) {
        unreadTotal = total
        unreadWindows = windows

        if let button = statusItem.button {
            if let badge = UnreadRouter.formatBadgeCount(total) {
                button.title = " \(badge)"
                button.toolTip = "Focus Window · \(windows) 个窗口有未读消息"
            } else {
                button.title = ""
                button.toolTip = "Focus Window"
            }
        }
        rebuildMenu()
    }

    private func rebuildMenu() {
        menu.removeAllItems()

        let restoreItem = NSMenuItem(
            title: "恢复窗口",
            action: #selector(handleRestoreWindow),
            keyEquivalent: ""
        )
        restoreItem.target = self
        menu.addItem(restoreItem)

        if let badge = UnreadRouter.formatBadgeCount(unreadTotal) {
            let unreadItem = NSMenuItem(
                title: "查看未读 (\(badge))",
                action: #selector(handleOpenUnread),
                keyEquivalent: ""
            )
            unreadItem.target = self
            menu.addItem(unreadItem)
        }

        menu.addItem(.separator())

        let themeMenuItem = NSMenuItem(title: "颜色模式", action: nil, keyEquivalent: "")
        let themeSubmenu = NSMenu()
        for mode in ThemeMode.allCases {
            let item = NSMenuItem(
                title: mode.displayName,
                action: #selector(handleSelectTheme(_:)),
                keyEquivalent: ""
            )
            item.target = self
            item.representedObject = mode.winCode
            item.state = (coordinator.theme == mode) ? .on : .off
            themeSubmenu.addItem(item)
        }
        themeMenuItem.submenu = themeSubmenu
        menu.addItem(themeMenuItem)

        let settingsItem = NSMenuItem(
            title: "设置…",
            action: #selector(handleOpenSettings),
            keyEquivalent: ","
        )
        settingsItem.target = self
        menu.addItem(settingsItem)

        menu.addItem(.separator())

        let quitItem = NSMenuItem(
            title: "退出并恢复所有窗口",
            action: #selector(handleQuit),
            keyEquivalent: "q"
        )
        quitItem.target = self
        menu.addItem(quitItem)
    }

    @objc private func handleRestoreWindow() {
        onRestoreWindow()
    }

    @objc private func handleOpenUnread() {
        onRestoreWindow()
        coordinator.openPrimaryUnread()
    }

    @objc private func handleSelectTheme(_ sender: NSMenuItem) {
        guard let code = sender.representedObject as? Int else { return }
        coordinator.setTheme(ThemeMode(rawNumber: code))
        rebuildMenu()
    }

    @objc private func handleOpenSettings() {
        onRestoreWindow()
        coordinator.activeSheet = .settings
    }

    @objc private func handleQuit() {
        coordinator.restoreAllManagedWindowsOnExit()
        NSApp.terminate(nil)
    }

    private static func makeTemplateIcon() -> NSImage {
        let size = NSSize(width: 18, height: 18)
        let image = NSImage(size: size, flipped: false) { rect in
            NSColor.labelColor.setStroke()
            let outer = NSBezierPath(
                roundedRect: rect.insetBy(dx: 2.2, dy: 2.8),
                xRadius: 3.2,
                yRadius: 3.2
            )
            outer.lineWidth = 1.5
            outer.stroke()

            let divider = NSBezierPath()
            divider.move(to: NSPoint(x: 7.2, y: 3.2))
            divider.line(to: NSPoint(x: 7.2, y: 14.8))
            divider.lineWidth = 1.4
            divider.stroke()
            return true
        }
        image.isTemplate = true
        return image
    }
}
