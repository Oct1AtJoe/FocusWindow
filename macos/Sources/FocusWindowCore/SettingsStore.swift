import Foundation

public final class SettingsStore: Sendable {
    public let fileURL: URL

    public init(fileURL: URL? = nil) {
        if let fileURL {
            self.fileURL = fileURL
        } else {
            let appSupport = FileManager.default.urls(
                for: .applicationSupportDirectory,
                in: .userDomainMask
            ).first ?? URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/Application Support", isDirectory: true)
            self.fileURL = appSupport
                .appendingPathComponent("FocusWindow", isDirectory: true)
                .appendingPathComponent("FocusWindow.json")
        }
    }

    public func loadThrowing() throws -> AppSettings {
        guard FileManager.default.fileExists(atPath: fileURL.path) else {
            return AppSettings()
        }
        let data = try Data(contentsOf: fileURL)
        return try JSONDecoder().decode(AppSettings.self, from: data)
    }

    public func load() -> AppSettings {
        (try? loadThrowing()) ?? AppSettings()
    }

    public func save(_ settings: AppSettings) throws {
        let fm = FileManager.default
        let dir = fileURL.deletingLastPathComponent()
        if !fm.fileExists(atPath: dir.path) {
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(settings)
        let tempURL = dir.appendingPathComponent(fileURL.lastPathComponent + ".tmp")
        try data.write(to: tempURL, options: .atomic)
        if fm.fileExists(atPath: fileURL.path) {
            _ = try fm.replaceItemAt(fileURL, withItemAt: tempURL)
        } else {
            try fm.moveItem(at: tempURL, to: fileURL)
        }
    }

    /// 自动复用最小空闲正整数默认编号（1, 2, 3, ...），对齐 Windows `next_free_number`。
    public static func nextFreeNumber<S: Sequence>(usedNumbers: S) -> Int where S.Element == Int {
        let used = Set(usedNumbers.filter { $0 > 0 })
        var candidate = 1
        while used.contains(candidate) {
            candidate += 1
        }
        return candidate
    }
}

public extension AppSettings {
    static func isStableAccountKey(_ key: String) -> Bool {
        key.hasPrefix("wechat:account:") || key.hasPrefix("qq:account:")
    }

    mutating func setNote(_ note: String, forKey key: String) {
        let trimmed = note.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            notes.removeValue(forKey: key)
        } else {
            notes[key] = trimmed
        }
        if let idx = order.firstIndex(where: { $0.key == key }) {
            order[idx].note = trimmed
        }
    }

    func note(forKey key: String) -> String? {
        if let saved = notes[key], !saved.isEmpty {
            return saved
        }
        if let entry = order.first(where: { $0.key == key }), !entry.note.isEmpty {
            return entry.note
        }
        let prefix = "\(key)-"
        if let entry = order.first(where: { $0.key.hasPrefix(prefix) }), !entry.note.isEmpty {
            return entry.note
        }
        return nil
    }

    mutating func setProfile(_ profile: AccountProfile, forKey key: String) {
        profiles[key] = profile
    }

    func profile(forKey key: String) -> AccountProfile? {
        profiles[key]
    }

    func rank(forKey key: String) -> Int {
        if let idx = order.firstIndex(where: { $0.key == key }) {
            return idx
        }
        let prefix = "\(key)-"
        if let idx = order.firstIndex(where: { $0.key.hasPrefix(prefix) }) {
            return idx
        }
        return Int.max
    }

    /// 持久化在线窗口顺序，并保留暂时离线的稳定账号键顺序（最多 64 条）。
    mutating func rememberOrder(windows: [ManagedWindow]) {
        guard !windows.isEmpty else { return }
        var next: [OrderEntry] = []
        next.reserveCapacity(max(order.count, windows.count))

        for window in windows {
            let key = window.stableKey
            if Self.isStableAccountKey(key), !window.note.isEmpty {
                notes[key] = window.note
            }
            if !next.contains(where: { $0.key == key }) {
                next.append(OrderEntry(key: key, note: window.note))
            }
        }

        for entry in order {
            if next.count >= 64 {
                break
            }
            if Self.isStableAccountKey(entry.key), !next.contains(where: { $0.key == entry.key }) {
                let keptNote = notes[entry.key] ?? entry.note
                next.append(OrderEntry(key: entry.key, note: keptNote))
            }
        }

        order = next
    }
}
