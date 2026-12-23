import Foundation

public enum ClientKind: String, Codable, Hashable, CaseIterable, Sendable {
    case wechat
    case qq

    public var bundleIdentifiers: [String] {
        switch self {
        case .wechat:
            return ["com.tencent.xinWeChat"]
        case .qq:
            return ["com.tencent.qq"]
        }
    }

    public var displayName: String {
        switch self {
        case .wechat:
            return "微信"
        case .qq:
            return "QQ"
        }
    }

    public var defaultAppPaths: [String] {
        switch self {
        case .wechat:
            return ["/Applications/WeChat.app", "/Applications/微信.app"]
        case .qq:
            return ["/Applications/QQ.app"]
        }
    }

    public static func from(bundleIdentifier: String) -> ClientKind? {
        let lower = bundleIdentifier.lowercased()
        for kind in Self.allCases {
            if kind.bundleIdentifiers.contains(where: { $0.lowercased() == lower }) {
                return kind
            }
        }
        return nil
    }
}

public enum BadgeMode: String, Codable, Hashable, CaseIterable, Sendable {
    case account
    case initial
    case local
}

public struct AccountProfile: Codable, Equatable, Sendable {
    public var tone: Int?
    public var showName: Bool
    public var mode: BadgeMode?
    public var avatarPath: String?

    enum CodingKeys: String, CodingKey {
        case tone
        case showName = "show_name"
        case mode
        case avatarPath = "avatar_path"
    }

    public init(
        tone: Int? = nil,
        showName: Bool = false,
        mode: BadgeMode? = nil,
        avatarPath: String? = nil
    ) {
        self.tone = tone
        self.showName = showName
        self.mode = mode
        self.avatarPath = avatarPath
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.tone = try container.decodeIfPresent(Int.self, forKey: .tone)
        self.showName = try container.decodeIfPresent(Bool.self, forKey: .showName) ?? false
        self.mode = try container.decodeIfPresent(BadgeMode.self, forKey: .mode)
        self.avatarPath = try container.decodeIfPresent(String.self, forKey: .avatarPath)
    }

    public func resolvedMode() -> BadgeMode {
        if let mode {
            return mode
        }
        if !showName && avatarPath != nil {
            return .local
        }
        if showName {
            return .initial
        }
        return .account
    }
}

/// 兼容 Windows `FocusWindow.json` 的主题数值（204/205/206 或 0/1/2）及字符串形式。
public enum ThemeMode: Equatable, Hashable, CaseIterable, Codable, Sendable {
    case system
    case light
    case dark

    public var displayName: String {
        switch self {
        case .system: return "跟随系统"
        case .light: return "浅色"
        case .dark: return "深色"
        }
    }

    public var winCode: Int {
        switch self {
        case .system: return 204
        case .light: return 205
        case .dark: return 206
        }
    }

    public init(rawNumber: Int) {
        switch rawNumber {
        case 205, 1:
            self = .light
        case 206, 2:
            self = .dark
        default:
            self = .system
        }
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if let number = try? container.decode(Int.self) {
            self = ThemeMode(rawNumber: number)
            return
        }
        if let text = try? container.decode(String.self) {
            switch text.lowercased() {
            case "light": self = .light
            case "dark": self = .dark
            default: self = .system
            }
            return
        }
        self = .system
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(winCode)
    }
}

/// 对应 Windows `Vec<(String, String)>`，序列化为 JSON 二元数组 `[key, note]`。
public struct OrderEntry: Codable, Equatable, Sendable {
    public var key: String
    public var note: String

    public init(key: String, note: String) {
        self.key = key
        self.note = note
    }

    public init(from decoder: Decoder) throws {
        var container = try decoder.unkeyedContainer()
        self.key = try container.decode(String.self)
        self.note = (try? container.decode(String.self)) ?? ""
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.unkeyedContainer()
        try container.encode(key)
        try container.encode(note)
    }
}

public struct AppSettings: Codable, Equatable, Sendable {
    public var theme: ThemeMode
    public var collapsed: Bool
    public var window: [Int]?
    public var maximized: Bool
    public var order: [OrderEntry]
    public var notes: [String: String]
    public var profiles: [String: AccountProfile]
    public var autoAttachAuthorized: Bool?

    enum CodingKeys: String, CodingKey {
        case theme
        case collapsed
        case window
        case maximized
        case order
        case notes
        case profiles
        case autoAttachAuthorized = "auto_attach_authorized"
    }

    public init(
        theme: ThemeMode = .system,
        collapsed: Bool = false,
        window: [Int]? = nil,
        maximized: Bool = false,
        order: [OrderEntry] = [],
        notes: [String: String] = [:],
        profiles: [String: AccountProfile] = [:],
        autoAttachAuthorized: Bool? = nil
    ) {
        self.theme = theme
        self.collapsed = collapsed
        self.window = window
        self.maximized = maximized
        self.order = order
        self.notes = notes
        self.profiles = profiles
        self.autoAttachAuthorized = autoAttachAuthorized
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.theme = try container.decodeIfPresent(ThemeMode.self, forKey: .theme) ?? .system
        self.collapsed = try container.decodeIfPresent(Bool.self, forKey: .collapsed) ?? false
        self.window = try container.decodeIfPresent([Int].self, forKey: .window)
        self.maximized = try container.decodeIfPresent(Bool.self, forKey: .maximized) ?? false
        self.order = try container.decodeIfPresent([OrderEntry].self, forKey: .order) ?? []
        self.notes = try container.decodeIfPresent([String: String].self, forKey: .notes) ?? [:]
        self.profiles = try container.decodeIfPresent([String: AccountProfile].self, forKey: .profiles) ?? [:]
        self.autoAttachAuthorized = try container.decodeIfPresent(Bool.self, forKey: .autoAttachAuthorized)
    }
}

public struct WindowIdentity: Hashable, Codable, Sendable {
    public let kind: ClientKind
    public let pid: Int32
    public let windowNumber: Int
    public let stableKey: String

    public init(kind: ClientKind, pid: Int32, windowNumber: Int, stableKey: String) {
        self.kind = kind
        self.pid = pid
        self.windowNumber = windowNumber
        self.stableKey = stableKey
    }

    public var id: String {
        "\(kind.rawValue)-\(pid)-\(windowNumber)"
    }
}

public struct ManagedWindow: Identifiable, Equatable, Sendable {
    public static let tonePaletteCount = 6

    public let id: String
    public let kind: ClientKind
    public let pid: Int32
    public let windowNumber: Int
    public var stableKey: String
    public var title: String
    public var number: Int
    public var note: String
    public var tone: Int?
    public var badgeMode: BadgeMode
    public var avatarPath: String?
    public var unreadCount: Int
    public var isDocked: Bool
    public var isMinimized: Bool
    public var isHiddenByHost: Bool
    public var lastError: String?

    public init(
        id: String,
        kind: ClientKind,
        pid: Int32,
        windowNumber: Int,
        stableKey: String,
        title: String,
        number: Int = 1,
        note: String = "",
        tone: Int? = nil,
        badgeMode: BadgeMode = .account,
        avatarPath: String? = nil,
        unreadCount: Int = 0,
        isDocked: Bool = false,
        isMinimized: Bool = false,
        isHiddenByHost: Bool = false,
        lastError: String? = nil
    ) {
        self.id = id
        self.kind = kind
        self.pid = pid
        self.windowNumber = windowNumber
        self.stableKey = stableKey
        self.title = title
        self.number = number
        self.note = note
        self.tone = tone
        self.badgeMode = badgeMode
        self.avatarPath = avatarPath
        self.unreadCount = unreadCount
        self.isDocked = isDocked
        self.isMinimized = isMinimized
        self.isHiddenByHost = isHiddenByHost
        self.lastError = lastError
    }

    public var displayName: String {
        let trimmed = note.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty {
            return trimmed
        }
        return "\(kind.displayName) \(number)"
    }

    public var statusText: String {
        let state: String
        if isDocked {
            state = "已接入"
        } else if lastError != nil {
            state = "接入失败"
        } else {
            state = "独立窗口"
        }
        return "\(kind.displayName) · \(state)"
    }

    public var resolvedToneIndex: Int {
        let base = tone ?? max(0, number - 1)
        let mod = base % Self.tonePaletteCount
        return mod >= 0 ? mod : mod + Self.tonePaletteCount
    }

    public var badgeText: String {
        let initial = Self.noteInitial(note)
        if !initial.isEmpty {
            return initial
        }
        switch kind {
        case .qq:
            return "Q\(number)"
        case .wechat:
            return String(format: "%02d", number)
        }
    }

    /// 仅已接入窗口计入有效未读。
    public var effectiveUnreadCount: Int {
        isDocked ? max(0, unreadCount) : 0
    }

    public var hasUnread: Bool {
        effectiveUnreadCount > 0
    }

    public static func noteInitial(_ note: String) -> String {
        let trimmed = note.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let first = trimmed.first else {
            return ""
        }
        if first.isASCII && first.isLowercase {
            return String(first).uppercased()
        }
        return String(first)
    }
}
