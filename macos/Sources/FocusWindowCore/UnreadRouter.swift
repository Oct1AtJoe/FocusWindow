import Foundation

public enum UnreadRouter {
    /// 仅汇总已接入窗口的有效未读总数。
    public static func totalUnread(in windows: [ManagedWindow]) -> Int {
        windows.reduce(0) { $0 + $1.effectiveUnreadCount }
    }

    /// 仅统计已接入且有未读消息的窗口个数。
    public static func unreadWindowCount(in windows: [ManagedWindow]) -> Int {
        windows.filter { $0.hasUnread }.count
    }

    /// 格式化角标文本：`0` -> `nil`，`1..9` -> `"1".."9"`，`>=10` -> `"9+"`。
    public static func formatBadgeCount(_ count: Int) -> String? {
        if count <= 0 {
            return nil
        }
        return count <= 9 ? "\(count)" : "9+"
    }

    /// 按有效未读数降序、同数按侧栏顺序优先排列全部已接入未读窗口。
    public static func rankedUnreadWindows(in windows: [ManagedWindow]) -> [ManagedWindow] {
        windows.enumerated()
            .filter { $0.element.hasUnread }
            .sorted { lhs, rhs in
                if lhs.element.effectiveUnreadCount != rhs.element.effectiveUnreadCount {
                    return lhs.element.effectiveUnreadCount > rhs.element.effectiveUnreadCount
                }
                return lhs.offset < rhs.offset
            }
            .map { $0.element }
    }

    /// 首选未读目标（用于菜单栏「查看未读 (N)」）。
    public static func primaryUnreadTarget(in windows: [ManagedWindow]) -> ManagedWindow? {
        rankedUnreadWindows(in: windows).first
    }

    /// 跳到下一个未读目标（按未读数降序、同数按侧栏顺序优先；若当前已在队首且另有未读目标则轮转至下一位）。
    public static func nextUnreadTarget(
        in windows: [ManagedWindow],
        currentWindowID: String?
    ) -> ManagedWindow? {
        let ranked = rankedUnreadWindows(in: windows)
        guard !ranked.isEmpty else {
            return nil
        }
        guard let currentWindowID,
              let idx = ranked.firstIndex(where: { $0.id == currentWindowID }) else {
            return ranked[0]
        }
        if ranked.count == 1 {
            return ranked[0]
        }
        return ranked[(idx + 1) % ranked.count]
    }
}
