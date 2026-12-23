import AppKit
import FocusWindowCore
import SwiftUI
import UniformTypeIdentifiers

public struct OrbitRailView: View {
    @ObservedObject public var coordinator: WindowCoordinator
    @State private var draggingWindowID: String?

    public init(coordinator: WindowCoordinator) {
        self.coordinator = coordinator
    }

    public var body: some View {
        let palette = coordinator.palette
        let collapsed = coordinator.collapsed
        let radius = OrbitMetrics.railCornerRadius(collapsed: collapsed)

        ZStack {
            RoundedRectangle(cornerRadius: radius, style: .continuous)
                .fill(Color(rgbHex: palette.rail))
                .overlay(
                    RoundedRectangle(cornerRadius: radius, style: .continuous)
                        .strokeBorder(Color(rgbHex: palette.divider), lineWidth: 1)
                )
                .shadow(
                    color: Color.black.opacity(palette.isDark ? 0.42 : 0.14),
                    radius: 10,
                    x: 0,
                    y: 4
                )

            VStack(spacing: 0) {
                headerBar(palette: palette, collapsed: collapsed)

                if !coordinator.isAccessibilityTrusted {
                    permissionGuideCard(palette: palette, collapsed: collapsed)
                        .frame(maxHeight: .infinity)
                } else {
                    accountListArea(palette: palette, collapsed: collapsed)
                }

                if let banner = coordinator.statusBanner, !collapsed {
                    Text(banner)
                        .font(.system(size: 11, weight: .medium))
                        .foregroundColor(Color(rgbHex: palette.ink))
                        .lineLimit(2)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            RoundedRectangle(cornerRadius: 8, style: .continuous)
                                .fill(Color(rgbHex: palette.muted))
                        )
                        .padding(.horizontal, 10)
                        .padding(.bottom, 6)
                }

                footerBar(palette: palette, collapsed: collapsed)
            }
        }
        .padding(OrbitMetrics.railInset)
        .frame(
            width: OrbitMetrics.railWidth(collapsed: collapsed),
            alignment: .center
        )
        .frame(maxHeight: .infinity)
    }

    // MARK: - 顶栏

    private func headerBar(palette: OrbitPalette, collapsed: Bool) -> some View {
        HStack(spacing: 8) {
            if !collapsed {
                Text("Focus Window")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(Color(rgbHex: palette.ink))
                    .lineLimit(1)
                Spacer(minLength: 4)
            }

            Button {
                coordinator.toggleCollapsed()
            } label: {
                Image(systemName: collapsed ? "sidebar.right" : "sidebar.left")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(Color(rgbHex: palette.railIcon))
                    .frame(width: 34, height: 34)
                    .background(
                        Circle()
                            .fill(Color(rgbHex: palette.muted).opacity(0.65))
                    )
            }
            .buttonStyle(.plain)
            .help(collapsed ? "展开侧栏 (⌥B)" : "收起侧栏 (⌥B)")
        }
        .padding(.horizontal, collapsed ? 0 : 14)
        .frame(height: 54)
        .frame(maxWidth: .infinity)
    }

    // MARK: - 权限引导卡片

    private func permissionGuideCard(palette: OrbitPalette, collapsed: Bool) -> some View {
        VStack(spacing: 10) {
            Image(systemName: "hand.raised.circle.fill")
                .font(.system(size: collapsed ? 24 : 30))
                .foregroundColor(Color(rgbHex: palette.accent))

            if collapsed {
                Button {
                    coordinator.requestAccessibilityPermission()
                } label: {
                    Text("授权")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundColor(Color(rgbHex: palette.onAccent))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(Capsule().fill(Color(rgbHex: palette.accent)))
                }
                .buttonStyle(.plain)
                .help("需要「辅助功能」权限来贴合管理微信与 QQ 窗口")

                Button {
                    coordinator.recheckAccessibilityPermission()
                } label: {
                    Image(systemName: "arrow.clockwise")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundColor(Color(rgbHex: palette.railIcon))
                        .frame(width: 28, height: 28)
                        .background(Circle().fill(Color(rgbHex: palette.muted)))
                }
                .buttonStyle(.plain)
                .help("重新检测权限")
            } else {
                Text("需要辅助功能权限")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundColor(Color(rgbHex: palette.ink))

                Text("仅用于贴合管理微信/QQ 窗口位置与标题未读，不申请屏幕录制，不读取聊天正文。")
                    .font(.system(size: 11))
                    .foregroundColor(Color(rgbHex: palette.minor))
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)

                Button {
                    coordinator.requestAccessibilityPermission()
                } label: {
                    Text("打开系统设置")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundColor(Color(rgbHex: palette.onAccent))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 7)
                        .background(
                            RoundedRectangle(cornerRadius: 8, style: .continuous)
                                .fill(Color(rgbHex: palette.accent))
                        )
                }
                .buttonStyle(.plain)

                Button {
                    coordinator.recheckAccessibilityPermission()
                } label: {
                    Text("重新检测")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundColor(Color(rgbHex: palette.ink))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 6)
                        .background(
                            RoundedRectangle(cornerRadius: 8, style: .continuous)
                                .fill(Color(rgbHex: palette.muted))
                        )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.horizontal, collapsed ? 6 : 14)
        .padding(.vertical, 10)
    }

    // MARK: - 账号列表

    private func accountListArea(palette: OrbitPalette, collapsed: Bool) -> some View {
        let items = coordinator.visibleWindows
        let coordRef = coordinator

        return ScrollView(.vertical, showsIndicators: false) {
            LazyVStack(spacing: 6) {
                if items.isEmpty && coordinator.onlyUnread {
                    emptyUnreadView(palette: palette, collapsed: collapsed)
                } else if items.isEmpty {
                    emptyDiscoveredView(palette: palette, collapsed: collapsed)
                } else {
                    ForEach(items) { window in
                        AccountRowView(
                            window: window,
                            isActive: window.id == coordinator.activeWindowID,
                            collapsed: collapsed,
                            palette: palette,
                            onTap: {
                                coordinator.selectOrDockWindow(id: window.id)
                            },
                            onDockOrSwitch: {
                                coordinator.selectOrDockWindow(id: window.id)
                            },
                            onEdit: {
                                coordinator.activeSheet = .editAccount(windowID: window.id)
                            },
                            onPinFirst: {
                                coordinator.pinWindowFirst(id: window.id)
                            },
                            onLocate: {
                                coordinator.locateWindow(id: window.id)
                            },
                            onDetach: {
                                coordinator.detachWindow(id: window.id)
                            }
                        )
                        .onDrag {
                            guard !coordinator.onlyUnread else {
                                return NSItemProvider()
                            }
                            draggingWindowID = window.id
                            return NSItemProvider(object: window.id as NSString)
                        }
                        .onDrop(
                            of: [UTType.plainText],
                            delegate: AccountDropDelegate(
                                targetID: window.id,
                                allowReorder: !coordinator.onlyUnread,
                                draggingID: $draggingWindowID,
                                onMove: { [weak coordRef] sourceID, targetID in
                                    coordRef?.moveWindow(fromID: sourceID, toID: targetID)
                                }
                            )
                        )
                    }
                }

                addAccountRow(palette: palette, collapsed: collapsed)
            }
            .padding(.horizontal, collapsed ? 6 : 8)
            .padding(.vertical, 4)
        }
        .frame(maxHeight: .infinity)
    }

    private func emptyUnreadView(palette: OrbitPalette, collapsed: Bool) -> some View {
        Button {
            coordinator.toggleOnlyUnread()
        } label: {
            VStack(spacing: 4) {
                Image(systemName: "checkmark.circle")
                    .font(.system(size: 16))
                    .foregroundColor(Color(rgbHex: palette.minor))
                Text(collapsed ? "无未读" : "暂无未读 · 显示全部")
                    .font(.system(size: 11, weight: .medium))
                    .foregroundColor(Color(rgbHex: palette.minor))
                    .multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 10)
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(Color(rgbHex: palette.muted).opacity(0.6))
            )
        }
        .buttonStyle(.plain)
    }

    private func emptyDiscoveredView(palette: OrbitPalette, collapsed: Bool) -> some View {
        VStack(spacing: 6) {
            Image(systemName: "macwindow.badge.plus")
                .font(.system(size: 18))
                .foregroundColor(Color(rgbHex: palette.minor))
            if !collapsed {
                Text("未发现微信或 QQ 窗口")
                    .font(.system(size: 11, weight: .medium))
                    .foregroundColor(Color(rgbHex: palette.minor))
                    .multilineTextAlignment(.center)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 12)
    }

    private func addAccountRow(palette: OrbitPalette, collapsed: Bool) -> some View {
        Button {
            coordinator.activeSheet = .addAccount
        } label: {
            HStack(spacing: 10) {
                ZStack {
                    Circle()
                        .strokeBorder(
                            Color(rgbHex: palette.minor).opacity(0.55),
                            style: StrokeStyle(lineWidth: 1.4, dash: [3, 3])
                        )
                        .frame(width: 40, height: 40)
                    Image(systemName: "plus")
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundColor(Color(rgbHex: palette.railIcon))
                }
                if !collapsed {
                    Text("添加账号")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundColor(Color(rgbHex: palette.ink))
                    Spacer()
                }
            }
            .frame(maxWidth: .infinity, alignment: collapsed ? .center : .leading)
            .padding(.horizontal, collapsed ? 0 : 8)
            .frame(height: 52)
        }
        .buttonStyle(.plain)
        .help("添加或启动微信 / QQ 账号")
    }

    // MARK: - 底栏操作

    private func footerBar(palette: OrbitPalette, collapsed: Bool) -> some View {
        VStack(spacing: 6) {
            railToolButton(
                title: "只看未读",
                systemImage: coordinator.onlyUnread ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle",
                isActive: coordinator.onlyUnread,
                collapsed: collapsed,
                palette: palette,
                helpText: "切换只看未读 (⌥U)"
            ) {
                coordinator.toggleOnlyUnread()
            }

            railToolButton(
                title: "下一个未读",
                systemImage: "arrow.down.circle",
                isActive: false,
                collapsed: collapsed,
                palette: palette,
                helpText: "跳到下一个未读账号 (⌥↓)"
            ) {
                coordinator.jumpToNextUnread()
            }

            Rectangle()
                .fill(Color(rgbHex: palette.divider))
                .frame(height: 1)
                .padding(.horizontal, 10)
                .padding(.vertical, 2)

            railToolButton(
                title: "设置",
                systemImage: "gearshape",
                isActive: false,
                collapsed: collapsed,
                palette: palette,
                helpText: "设置与窗口管理"
            ) {
                coordinator.activeSheet = .settings
            }
        }
        .padding(.horizontal, collapsed ? 8 : 10)
        .padding(.top, 6)
        .padding(.bottom, 12)
    }

    private func railToolButton(
        title: String,
        systemImage: String,
        isActive: Bool,
        collapsed: Bool,
        palette: OrbitPalette,
        helpText: String,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: systemImage)
                    .font(.system(size: 15, weight: .medium))
                    .foregroundColor(isActive ? Color(rgbHex: palette.onAccent) : Color(rgbHex: palette.railIcon))
                    .frame(width: 22)
                if !collapsed {
                    Text(title)
                        .font(.system(size: 13, weight: .medium))
                        .foregroundColor(isActive ? Color(rgbHex: palette.onAccent) : Color(rgbHex: palette.ink))
                    Spacer()
                }
            }
            .frame(maxWidth: .infinity, alignment: collapsed ? .center : .leading)
            .padding(.horizontal, collapsed ? 0 : 10)
            .frame(height: 36)
            .background(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(isActive ? Color(rgbHex: palette.accent) : Color.clear)
            )
        }
        .buttonStyle(.plain)
        .help(helpText)
    }
}

// MARK: - 账号行

private struct AccountRowView: View {
    let window: ManagedWindow
    let isActive: Bool
    let collapsed: Bool
    let palette: OrbitPalette
    let onTap: () -> Void
    let onDockOrSwitch: () -> Void
    let onEdit: () -> Void
    let onPinFirst: () -> Void
    let onLocate: () -> Void
    let onDetach: () -> Void

    @State private var isHovered = false

    var body: some View {
        Button(action: onTap) {
            HStack(spacing: 10) {
                avatarView

                if !collapsed {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(window.displayName)
                            .font(.system(size: 13.5, weight: isActive ? .bold : .semibold))
                            .foregroundColor(Color(rgbHex: palette.ink))
                            .lineLimit(1)
                        Text(window.statusText)
                            .font(.system(size: 11))
                            .foregroundColor(
                                window.lastError != nil
                                    ? Color(rgbHex: palette.danger)
                                    : Color(rgbHex: palette.minor)
                            )
                            .lineLimit(1)
                    }
                    Spacer(minLength: 4)
                    if let badge = UnreadRouter.formatBadgeCount(window.effectiveUnreadCount) {
                        Text(badge)
                            .font(.system(size: 10.5, weight: .bold))
                            .foregroundColor(.white)
                            .padding(.horizontal, 6)
                            .frame(minWidth: 19, minHeight: 19)
                            .background(Capsule().fill(Color(rgbHex: palette.badge)))
                    }
                }
            }
            .padding(.horizontal, collapsed ? 0 : 8)
            .frame(maxWidth: .infinity, alignment: collapsed ? .center : .leading)
            .frame(height: collapsed ? 54 : 58)
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(rowBackground)
            )
            .overlay(alignment: .leading) {
                if isActive {
                    RoundedRectangle(cornerRadius: 2, style: .continuous)
                        .fill(Color(rgbHex: palette.indicator))
                        .frame(width: 3.5, height: 24)
                        .padding(.leading, 2)
                }
            }
        }
        .buttonStyle(.plain)
        .onHover { hovering in
            isHovered = hovering
        }
        .help("\(window.displayName)（\(window.statusText)）")
        .contextMenu {
            Button(window.isDocked ? "切换到此窗口" : "接入到侧栏") {
                onDockOrSwitch()
            }
            Button("修改备注与标识…") {
                onEdit()
            }
            Button("移到首位") {
                onPinFirst()
            }
            Button("定位窗口") {
                onLocate()
            }
            if window.isDocked {
                Divider()
                Button("弹出独立窗口") {
                    onDetach()
                }
            }
        }
    }

    private var rowBackground: Color {
        if isActive {
            return Color(rgbHex: palette.railHover)
        }
        if isHovered {
            return Color(rgbHex: palette.hover).opacity(0.7)
        }
        return Color.clear
    }

    private var avatarView: some View {
        ZStack {
            avatarCircle
                .frame(width: 40, height: 40)
                .opacity(window.isDocked ? 1.0 : 0.72)

            // 右下角平台矢量小徽章
            ZStack {
                Circle()
                    .fill(Color(rgbHex: palette.rail))
                    .frame(width: 17, height: 17)
                PlatformVectorIcon(kind: window.kind, size: 13)
            }
            .offset(x: 14, y: 14)

            // 收起态右上角未读红点/数字
            if collapsed, let badge = UnreadRouter.formatBadgeCount(window.effectiveUnreadCount) {
                Text(badge)
                    .font(.system(size: 9.5, weight: .bold))
                    .foregroundColor(.white)
                    .padding(.horizontal, 4)
                    .frame(minWidth: 16, minHeight: 16)
                    .background(Capsule().fill(Color(rgbHex: palette.badge)))
                    .offset(x: 15, y: -15)
            }
        }
        .frame(width: 44, height: 44)
    }

    @ViewBuilder
    private var avatarCircle: some View {
        if window.badgeMode == .local,
           let path = window.avatarPath,
           let nsImage = NSImage(contentsOfFile: path) {
            Image(nsImage: nsImage)
                .resizable()
                .scaledToFill()
                .clipShape(Circle())
                .overlay(
                    Circle().strokeBorder(Color(rgbHex: palette.divider), lineWidth: 1)
                )
        } else {
            ZStack {
                Circle()
                    .fill(OrbitPalette.toneColor(index: window.resolvedToneIndex))
                Text(window.badgeText)
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(.white)
            }
        }
    }
}

// MARK: - 拖拽排序代理

private struct AccountDropDelegate: DropDelegate {
    let targetID: String
    let allowReorder: Bool
    @Binding var draggingID: String?
    let onMove: @MainActor (String, String) -> Void

    func dropEntered(info: DropInfo) {
        guard allowReorder,
              let sourceID = draggingID,
              sourceID != targetID else {
            return
        }
        let move = onMove
        let target = targetID
        Task { @MainActor in
            move(sourceID, target)
        }
    }

    func performDrop(info: DropInfo) -> Bool {
        draggingID = nil
        return true
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        DropProposal(operation: allowReorder ? .move : .forbidden)
    }
}
