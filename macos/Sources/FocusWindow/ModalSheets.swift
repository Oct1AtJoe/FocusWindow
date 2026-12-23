import AppKit
import FocusWindowCore
import SwiftUI
import UniformTypeIdentifiers

public struct ModalSheetHostView: View {
    public let sheet: ActiveSheet
    @ObservedObject public var coordinator: WindowCoordinator

    public init(sheet: ActiveSheet, coordinator: WindowCoordinator) {
        self.sheet = sheet
        self.coordinator = coordinator
    }

    public var body: some View {
        let palette = coordinator.palette
        Group {
            switch sheet {
            case .addAccount:
                AddAccountSheet(coordinator: coordinator, palette: palette)
            case .editAccount(let windowID):
                EditAccountSheet(windowID: windowID, coordinator: coordinator, palette: palette)
            case .settings:
                SettingsSheet(coordinator: coordinator, palette: palette)
            case .manageWindows:
                ManageWindowsSheet(coordinator: coordinator, palette: palette)
            case .shortcuts:
                ShortcutsSheet(coordinator: coordinator, palette: palette)
            case .confirmQuit:
                ConfirmQuitSheet(coordinator: coordinator, palette: palette)
            }
        }
        .background(Color(rgbHex: palette.paper))
        .foregroundColor(Color(rgbHex: palette.ink))
        .preferredColorScheme(palette.isDark ? .dark : .light)
    }
}

// MARK: - 添加账号

private struct AddAccountSheet: View {
    @ObservedObject var coordinator: WindowCoordinator
    let palette: OrbitPalette

    var body: some View {
        let undocked = coordinator.windows.filter { !$0.isDocked }

        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("添加账号")
                    .font(.system(size: 17, weight: .semibold))
                Spacer()
                Button("刷新") {
                    coordinator.refreshDiscovery(autoAttachIfAuthorized: false)
                }
                .buttonStyle(.bordered)
            }

            Text("接入已打开的独立窗口，或使用系统多开命令启动新的微信 / QQ 实例。")
                .font(.system(size: 12))
                .foregroundColor(Color(rgbHex: palette.minor))

            HStack(spacing: 10) {
                Button {
                    coordinator.launchClient(kind: .wechat)
                } label: {
                    HStack(spacing: 6) {
                        PlatformVectorIcon(kind: .wechat, size: 16)
                        Text("启动微信")
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 6)
                }
                .buttonStyle(.borderedProminent)
                .tint(Color(rgbHex: palette.accent))

                Button {
                    coordinator.launchClient(kind: .qq)
                } label: {
                    HStack(spacing: 6) {
                        PlatformVectorIcon(kind: .qq, size: 16)
                        Text("启动 QQ")
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 6)
                }
                .buttonStyle(.bordered)
            }

            Divider()

            HStack {
                Text("已发现的独立窗口 (\(undocked.count))")
                    .font(.system(size: 13, weight: .semibold))
                Spacer()
                if undocked.count > 1 {
                    Button("全部接入 (\(undocked.count))") {
                        coordinator.dockAllWindows()
                        coordinator.activeSheet = nil
                    }
                    .buttonStyle(.link)
                }
            }

            if undocked.isEmpty {
                VStack(spacing: 8) {
                    Text("当前没有待接入的独立窗口")
                        .font(.system(size: 12.5))
                        .foregroundColor(Color(rgbHex: palette.minor))
                    Text("请先登录微信或 QQ 主窗口，再点击「刷新」。")
                        .font(.system(size: 11.5))
                        .foregroundColor(Color(rgbHex: palette.minor))
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    VStack(spacing: 8) {
                        ForEach(undocked) { win in
                            HStack(spacing: 10) {
                                PlatformVectorIcon(kind: win.kind, size: 22)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(win.displayName)
                                        .font(.system(size: 13, weight: .semibold))
                                    Text("PID \(win.pid) · \(win.title.isEmpty ? win.kind.displayName : win.title)")
                                        .font(.system(size: 11))
                                        .foregroundColor(Color(rgbHex: palette.minor))
                                        .lineLimit(1)
                                }
                                Spacer()
                                Button("定位") {
                                    coordinator.locateWindow(id: win.id)
                                }
                                .buttonStyle(.bordered)
                                Button("接入") {
                                    coordinator.dockWindow(id: win.id)
                                    coordinator.activeSheet = nil
                                }
                                .buttonStyle(.borderedProminent)
                                .tint(Color(rgbHex: palette.accent))
                            }
                            .padding(10)
                            .background(
                                RoundedRectangle(cornerRadius: 10, style: .continuous)
                                    .fill(Color(rgbHex: palette.muted))
                            )
                        }
                    }
                }
            }

            HStack {
                Spacer()
                Button("关闭") {
                    coordinator.activeSheet = nil
                }
                .keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 440, height: 460)
    }
}

// MARK: - 修改备注与标识

private struct EditAccountSheet: View {
    let windowID: String
    @ObservedObject var coordinator: WindowCoordinator
    let palette: OrbitPalette

    @State private var noteText: String = ""
    @State private var selectedTone: Int = 0
    @State private var badgeMode: BadgeMode = .initial
    @State private var avatarPath: String?
    @State private var errorMessage: String?

    private var targetWindow: ManagedWindow? {
        coordinator.windows.first(where: { $0.id == windowID })
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("修改备注与标识")
                .font(.system(size: 17, weight: .semibold))

            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("账号备注")
                        .font(.system(size: 13, weight: .medium))
                    Spacer()
                    Text("\(noteText.trimmingCharacters(in: .whitespacesAndNewlines).utf16.count)/\(NoteValidator.maxUTF16Units)")
                        .font(.system(size: 11))
                        .foregroundColor(Color(rgbHex: palette.minor))
                }
                TextField("输入备注（最多 16 个字符）", text: $noteText)
                    .textFieldStyle(.roundedBorder)
                if let errorMessage {
                    Text(errorMessage)
                        .font(.system(size: 11.5))
                        .foregroundColor(Color(rgbHex: palette.danger))
                }
            }

            VStack(alignment: .leading, spacing: 8) {
                Text("侧栏标识样式")
                    .font(.system(size: 13, weight: .medium))
                Picker("标识样式", selection: $badgeMode) {
                    Text("备注首字 / 编号").tag(BadgeMode.initial)
                    Text("本地图片头像").tag(BadgeMode.local)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                Text("macOS 版不申请屏幕录制权限，默认以备注首字/编号或用户自选本地图片展示。")
                    .font(.system(size: 11))
                    .foregroundColor(Color(rgbHex: palette.minor))
            }

            if badgeMode == .local {
                HStack(spacing: 10) {
                    if let avatarPath, let img = NSImage(contentsOfFile: avatarPath) {
                        Image(nsImage: img)
                            .resizable()
                            .scaledToFill()
                            .frame(width: 40, height: 40)
                            .clipShape(Circle())
                    } else {
                        Circle()
                            .fill(Color(rgbHex: palette.muted))
                            .frame(width: 40, height: 40)
                            .overlay(Image(systemName: "photo").foregroundColor(Color(rgbHex: palette.minor)))
                    }
                    Text(avatarPath.map { URL(fileURLWithPath: $0).lastPathComponent } ?? "未选择图片")
                        .font(.system(size: 12))
                        .foregroundColor(Color(rgbHex: palette.minor))
                        .lineLimit(1)
                    Spacer()
                    Button("选择图片…") {
                        pickAvatarImage()
                    }
                    .buttonStyle(.bordered)
                }
            } else {
                VStack(alignment: .leading, spacing: 8) {
                    Text("标识色盘")
                        .font(.system(size: 13, weight: .medium))
                    HStack(spacing: 12) {
                        ForEach(0..<OrbitPalette.tones.count, id: \.self) { index in
                            Button {
                                selectedTone = index
                            } label: {
                                ZStack {
                                    Circle()
                                        .fill(OrbitPalette.toneColor(index: index))
                                        .frame(width: 30, height: 30)
                                    if selectedTone == index {
                                        Image(systemName: "checkmark")
                                            .font(.system(size: 12, weight: .bold))
                                            .foregroundColor(.white)
                                    }
                                }
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }

            Spacer()

            HStack {
                Button("恢复默认编号") {
                    coordinator.resetAccountNoteToDefault(windowID: windowID)
                    coordinator.activeSheet = nil
                }
                .buttonStyle(.bordered)

                Spacer()

                Button("取消") {
                    coordinator.activeSheet = nil
                }
                .keyboardShortcut(.cancelAction)

                Button("保存") {
                    saveChanges()
                }
                .buttonStyle(.borderedProminent)
                .tint(Color(rgbHex: palette.accent))
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 430, height: 480)
        .onAppear {
            if let win = targetWindow {
                noteText = win.note
                selectedTone = win.resolvedToneIndex
                badgeMode = (win.badgeMode == .local) ? .local : .initial
                avatarPath = win.avatarPath
            }
        }
    }

    private func pickAvatarImage() {
        let panel = NSOpenPanel()
        panel.title = "选择本地账号头像"
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.image]
        if panel.runModal() == .OK, let url = panel.url {
            avatarPath = url.path
            badgeMode = .local
        }
    }

    private func saveChanges() {
        let result = coordinator.updateAccountAppearance(
            windowID: windowID,
            note: noteText,
            tone: selectedTone,
            badgeMode: badgeMode,
            avatarPath: avatarPath
        )
        switch result {
        case .success:
            coordinator.activeSheet = nil
        case .failure(let error):
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - 设置弹窗

private struct SettingsSheet: View {
    @ObservedObject var coordinator: WindowCoordinator
    let palette: OrbitPalette

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("设置")
                .font(.system(size: 17, weight: .semibold))

            VStack(alignment: .leading, spacing: 6) {
                Text("颜色模式")
                    .font(.system(size: 13, weight: .medium))
                Picker("颜色模式", selection: Binding(
                    get: { coordinator.theme },
                    set: { coordinator.setTheme($0) }
                )) {
                    ForEach(ThemeMode.allCases, id: \.self) { mode in
                        Text(mode.displayName).tag(mode)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
            }

            Divider()

            Toggle(isOn: Binding(
                get: { !coordinator.collapsed },
                set: { _ in coordinator.toggleCollapsed() }
            )) {
                Text("展开左侧悬浮栏 (216 pt)")
                    .font(.system(size: 13))
            }

            Toggle(isOn: Binding(
                get: { coordinator.autoStartEnabled },
                set: { _ in coordinator.toggleAutoStart() }
            )) {
                Text("登录 macOS 时自动启动 Focus Window")
                    .font(.system(size: 13))
            }

            Toggle(isOn: Binding(
                get: { coordinator.autoAttachAuthorized },
                set: { coordinator.setAutoAttachAuthorized($0) }
            )) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("启动时自动接入已发现窗口")
                        .font(.system(size: 13))
                    Text("独立授权开关；关闭时仅列出候选窗口供手动接入。")
                        .font(.system(size: 11))
                        .foregroundColor(Color(rgbHex: palette.minor))
                }
            }

            Divider()

            HStack(spacing: 10) {
                Button("窗口管理…") {
                    coordinator.activeSheet = .manageWindows
                }
                .buttonStyle(.bordered)

                Button("快捷键说明…") {
                    coordinator.activeSheet = .shortcuts
                }
                .buttonStyle(.bordered)
            }

            Spacer()

            HStack {
                Button("退出并恢复全部窗口") {
                    coordinator.requestQuitWithConfirmation()
                }
                .foregroundColor(Color(rgbHex: palette.danger))

                Spacer()

                Button("完成") {
                    coordinator.activeSheet = nil
                }
                .buttonStyle(.borderedProminent)
                .tint(Color(rgbHex: palette.accent))
                .keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 440, height: 480)
    }
}

// MARK: - 窗口管理

private struct ManageWindowsSheet: View {
    @ObservedObject var coordinator: WindowCoordinator
    let palette: OrbitPalette

    var body: some View {
        let undockedCount = coordinator.windows.filter { !$0.isDocked }.count

        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("窗口管理")
                    .font(.system(size: 17, weight: .semibold))
                Spacer()
                if undockedCount > 0 {
                    Button("全部接入 (\(undockedCount))") {
                        coordinator.dockAllWindows()
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(Color(rgbHex: palette.accent))
                }
                Button("刷新") {
                    coordinator.refreshDiscovery(autoAttachIfAuthorized: false)
                }
                .buttonStyle(.bordered)
            }

            if coordinator.windows.isEmpty {
                VStack(spacing: 6) {
                    Text("未检测到微信或 QQ 窗口")
                        .font(.system(size: 13))
                        .foregroundColor(Color(rgbHex: palette.minor))
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    VStack(spacing: 8) {
                        ForEach(coordinator.windows) { win in
                            HStack(spacing: 10) {
                                PlatformVectorIcon(kind: win.kind, size: 22)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(win.displayName)
                                        .font(.system(size: 13, weight: .semibold))
                                    Text("PID \(win.pid) · \(win.statusText)")
                                        .font(.system(size: 11))
                                        .foregroundColor(Color(rgbHex: palette.minor))
                                }
                                Spacer()
                                Button("定位") {
                                    coordinator.locateWindow(id: win.id)
                                }
                                .buttonStyle(.bordered)
                                if win.isDocked {
                                    Button("弹出") {
                                        coordinator.detachWindow(id: win.id)
                                    }
                                    .buttonStyle(.bordered)
                                } else {
                                    Button("接入") {
                                        coordinator.dockWindow(id: win.id)
                                    }
                                    .buttonStyle(.borderedProminent)
                                    .tint(Color(rgbHex: palette.accent))
                                }
                            }
                            .padding(10)
                            .background(
                                RoundedRectangle(cornerRadius: 10, style: .continuous)
                                    .fill(Color(rgbHex: palette.muted))
                            )
                        }
                    }
                }
            }

            HStack {
                Button("返回设置") {
                    coordinator.activeSheet = .settings
                }
                Spacer()
                Button("关闭") {
                    coordinator.activeSheet = nil
                }
                .keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 500, height: 460)
    }
}

// MARK: - 快捷键说明

private struct ShortcutsSheet: View {
    @ObservedObject var coordinator: WindowCoordinator
    let palette: OrbitPalette

    private let items: [(String, String)] = [
        ("⌥ B", "收起 / 展开左侧悬浮栏"),
        ("⌥ U", "切换「只看未读」筛选"),
        ("⌥ ↓", "跳到下一个有未读的账号"),
        ("⌘ R / F5", "刷新发现独立窗口"),
        ("F2", "修改当前账号备注与标识"),
        ("⌘ ↑ / ⌘ ↓", "调整账号排序（未读筛选时禁用）"),
        ("Esc", "关闭当前浮层弹窗")
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("快捷键")
                .font(.system(size: 17, weight: .semibold))

            Text("快捷键仅在焦点位于 Focus Window 侧栏且非文本输入区时生效。")
                .font(.system(size: 12))
                .foregroundColor(Color(rgbHex: palette.minor))

            VStack(spacing: 8) {
                ForEach(items, id: \.0) { row in
                    HStack {
                        Text(row.0)
                            .font(.system(size: 12, weight: .semibold, design: .monospaced))
                            .padding(.horizontal, 8)
                            .padding(.vertical, 4)
                            .background(
                                RoundedRectangle(cornerRadius: 6, style: .continuous)
                                    .fill(Color(rgbHex: palette.muted))
                            )
                        Spacer()
                        Text(row.1)
                            .font(.system(size: 12.5))
                    }
                }
            }
            .padding(.top, 4)

            Spacer()

            HStack {
                Button("返回设置") {
                    coordinator.activeSheet = .settings
                }
                Spacer()
                Button("关闭") {
                    coordinator.activeSheet = nil
                }
                .keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 450, height: 440)
    }
}

// MARK: - 退出二次确认

private struct ConfirmQuitSheet: View {
    @ObservedObject var coordinator: WindowCoordinator
    let palette: OrbitPalette

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("退出 Focus Window？")
                .font(.system(size: 17, weight: .semibold))

            Text("退出前会自动恢复全部被隐藏或接管的微信与 QQ 窗口，不会关闭任何客户端会话。")
                .font(.system(size: 12.5))
                .foregroundColor(Color(rgbHex: palette.minor))
                .fixedSize(horizontal: false, vertical: true)

            Spacer()

            HStack {
                Spacer()
                Button("取消") {
                    coordinator.activeSheet = nil
                }
                .keyboardShortcut(.cancelAction)

                Button("退出并恢复全部窗口") {
                    coordinator.confirmQuitNow()
                }
                .buttonStyle(.borderedProminent)
                .tint(Color(rgbHex: palette.danger))
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 390, height: 220)
    }
}
