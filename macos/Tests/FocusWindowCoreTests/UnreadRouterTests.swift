import FocusWindowCore
import XCTest

final class UnreadRouterTests: XCTestCase {
    private func makeWindow(
        id: String,
        kind: ClientKind = .wechat,
        unread: Int,
        docked: Bool
    ) -> ManagedWindow {
        ManagedWindow(
            id: id,
            kind: kind,
            pid: 100,
            windowNumber: 1,
            stableKey: id,
            title: kind.displayName,
            number: 1,
            unreadCount: unread,
            isDocked: docked
        )
    }

    func testUndockedWindowsAreExcludedFromTotalsAndRouting() {
        let windows = [
            makeWindow(id: "undocked", unread: 99, docked: false),
            makeWindow(id: "docked-a", unread: 2, docked: true),
            makeWindow(id: "docked-b", unread: 0, docked: true)
        ]

        XCTAssertEqual(UnreadRouter.totalUnread(in: windows), 2)
        XCTAssertEqual(UnreadRouter.unreadWindowCount(in: windows), 1)
        XCTAssertEqual(UnreadRouter.primaryUnreadTarget(in: windows)?.id, "docked-a")
    }

    func testRankingSortsByUnreadDescendingThenSidebarOrder() {
        let windows = [
            makeWindow(id: "w1", unread: 3, docked: true),
            makeWindow(id: "w2", unread: 5, docked: true),
            makeWindow(id: "w3", unread: 5, docked: true),
            makeWindow(id: "w4", unread: 1, docked: true)
        ]

        let rankedIDs = UnreadRouter.rankedUnreadWindows(in: windows).map(\.id)
        XCTAssertEqual(rankedIDs, ["w2", "w3", "w1", "w4"])

        // 依次按「下一个未读」轮转
        XCTAssertEqual(UnreadRouter.nextUnreadTarget(in: windows, currentWindowID: nil)?.id, "w2")
        XCTAssertEqual(UnreadRouter.nextUnreadTarget(in: windows, currentWindowID: "w2")?.id, "w3")
        XCTAssertEqual(UnreadRouter.nextUnreadTarget(in: windows, currentWindowID: "w3")?.id, "w1")
        XCTAssertEqual(UnreadRouter.nextUnreadTarget(in: windows, currentWindowID: "w1")?.id, "w4")
        XCTAssertEqual(UnreadRouter.nextUnreadTarget(in: windows, currentWindowID: "w4")?.id, "w2")
    }

    func testBadgeCountFormatting() {
        XCTAssertNil(UnreadRouter.formatBadgeCount(-1))
        XCTAssertNil(UnreadRouter.formatBadgeCount(0))
        XCTAssertEqual(UnreadRouter.formatBadgeCount(1), "1")
        XCTAssertEqual(UnreadRouter.formatBadgeCount(9), "9")
        XCTAssertEqual(UnreadRouter.formatBadgeCount(10), "9+")
        XCTAssertEqual(UnreadRouter.formatBadgeCount(99), "9+")
    }
}
