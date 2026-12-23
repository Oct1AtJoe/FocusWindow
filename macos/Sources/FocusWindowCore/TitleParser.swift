import Foundation

public enum TitleParser {
    private static let bracketPairs: [(open: String, close: String)] = [
        ("(", ")"),
        ("[", "]"),
        ("（", "）"),
        ("【", "】")
    ]

    /// 严格对齐 Windows `src/client.rs::parse_title`：
    /// 识别合法微信 / QQ 主窗口标题并提取未读数；非主窗口、非法后缀或溢出大数返回 `nil`。
    public static func parseTitle(kind: ClientKind, title: String) -> Int? {
        let normalized = String(
            title.lowercased().unicodeScalars.filter { !$0.properties.isWhitespace }
        )
        guard !normalized.isEmpty else {
            return nil
        }

        let bases: [String]
        switch kind {
        case .wechat:
            bases = ["微信", "wechat", "weixin"]
        case .qq:
            bases = ["qq"]
        }

        for base in bases {
            let extra: String
            if normalized.hasPrefix(base) {
                extra = String(normalized.dropFirst(base.count))
            } else if normalized.hasSuffix(base) {
                extra = String(normalized.dropLast(base.count))
            } else {
                continue
            }

            if extra.isEmpty {
                return 0
            }

            for pair in bracketPairs {
                guard extra.hasPrefix(pair.open), extra.hasSuffix(pair.close),
                      extra.count >= pair.open.count + pair.close.count else {
                    continue
                }
                var inner = String(extra.dropFirst(pair.open.count).dropLast(pair.close.count))
                if inner.hasSuffix("+") {
                    inner.removeLast()
                }
                guard !inner.isEmpty,
                      inner.utf8.allSatisfy({ $0 >= 48 && $0 <= 57 }),
                      let parsed = UInt32(inner) else {
                    continue
                }
                return Int(parsed)
            }
        }
        return nil
    }

    /// 安全解析 Dock `AXStatusLabel`（如 `"3"`、`"99+"`），无法解析或为空返回 `0`。
    public static func parseDockBadge(_ statusLabel: String?) -> Int {
        guard let raw = statusLabel else {
            return 0
        }
        var trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return 0
        }
        if trimmed.hasSuffix("+") {
            trimmed.removeLast()
        }
        guard !trimmed.isEmpty,
              trimmed.utf8.allSatisfy({ $0 >= 48 && $0 <= 57 }),
              let parsed = UInt32(trimmed) else {
            return 0
        }
        return Int(parsed)
    }
}
