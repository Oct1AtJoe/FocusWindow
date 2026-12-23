import FocusWindowCore
import Foundation
import XCTest

final class SettingsStoreTests: XCTestCase {
    private func makeTempFileURL() -> URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("FocusWindowTests-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("FocusWindow.json")
    }

    func testSaveAndLoadRoundTrip() throws {
        let url = makeTempFileURL()
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }

        let store = SettingsStore(fileURL: url)
        var settings = AppSettings(
            theme: .dark,
            collapsed: true,
            window: [100, 120, 88, 680],
            maximized: false,
            order: [
                OrderEntry(key: "wechat:account:Alice", note: "工作号"),
                OrderEntry(key: "qq:account:Bob", note: "小企鹅")
            ],
            notes: ["wechat:account:Alice": "工作号"],
            profiles: [
                "wechat:account:Alice": AccountProfile(
                    tone: 2,
                    showName: true,
                    mode: .initial,
                    avatarPath: nil
                )
            ],
            autoAttachAuthorized: true
        )
        try store.save(settings)

        let reloaded = try store.loadThrowing()
        XCTAssertEqual(reloaded, settings)

        // 再次保存验证原子替换路径
        settings.theme = .light
        settings.collapsed = false
        try store.save(settings)
        XCTAssertEqual(try store.loadThrowing(), settings)
    }

    func testWindowsThemeCodeCompatibilityAndLegacyLongNote() throws {
        let raw = """
        {
          "theme": 206,
          "collapsed": true,
          "window": [100, 80, 1260, 850],
          "maximized": false,
          "order": [["wechat:account:Legacy", "这是一个超过十六个字符的旧版超长备注名称"]],
          "notes": {"wechat:account:Legacy": "这是一个超过十六个字符的旧版超长备注名称"}
        }
        """
        let decoded = try JSONDecoder().decode(AppSettings.self, from: Data(raw.utf8))
        XCTAssertEqual(decoded.theme, .dark)
        XCTAssertTrue(decoded.collapsed)
        XCTAssertEqual(decoded.window, [100, 80, 1260, 850])
        XCTAssertEqual(decoded.notes["wechat:account:Legacy"], "这是一个超过十六个字符的旧版超长备注名称")

        // 未知数值回退 .system；0/1/2 也兼容
        XCTAssertEqual(ThemeMode(rawNumber: 999), .system)
        XCTAssertEqual(ThemeMode(rawNumber: 204), .system)
        XCTAssertEqual(ThemeMode(rawNumber: 205), .light)
        XCTAssertEqual(ThemeMode(rawNumber: 206), .dark)
        XCTAssertEqual(ThemeMode(rawNumber: 0), .system)
        XCTAssertEqual(ThemeMode(rawNumber: 1), .light)
        XCTAssertEqual(ThemeMode(rawNumber: 2), .dark)
    }

    func testNextFreeNumberReusesSmallestGap() {
        XCTAssertEqual(SettingsStore.nextFreeNumber(usedNumbers: []), 1)
        XCTAssertEqual(SettingsStore.nextFreeNumber(usedNumbers: [1, 2]), 3)
        XCTAssertEqual(SettingsStore.nextFreeNumber(usedNumbers: [1, 3]), 2)
        XCTAssertEqual(SettingsStore.nextFreeNumber(usedNumbers: [2, 3]), 1)
        XCTAssertEqual(SettingsStore.nextFreeNumber(usedNumbers: [0, -1, 1, 2, 4]), 3)
    }

    func testRememberOrderPreservesOfflineStableAccountKeys() {
        var settings = AppSettings()
        let wx = ManagedWindow(
            id: "wechat-100-1",
            kind: .wechat,
            pid: 100,
            windowNumber: 1,
            stableKey: "wechat:account:Alice",
            title: "微信",
            number: 1,
            note: "小绿",
            isDocked: true
        )
        let qq = ManagedWindow(
            id: "qq-200-2",
            kind: .qq,
            pid: 200,
            windowNumber: 2,
            stableKey: "qq:account:Alice",
            title: "QQ",
            number: 2,
            note: "小企鹅",
            isDocked: true
        )
        settings.setNote("小绿", forKey: wx.stableKey)
        settings.setNote("小企鹅", forKey: qq.stableKey)
        settings.rememberOrder(windows: [wx, qq])

        // QQ 离线后只记住在线微信，不应擦除 QQ 的稳定键顺序和备注
        settings.rememberOrder(windows: [wx])
        XCTAssertEqual(settings.note(forKey: "qq:account:Alice"), "小企鹅")
        XCTAssertTrue(settings.order.contains(where: { $0.key == "qq:account:Alice" }))
        XCTAssertLessThan(
            settings.rank(forKey: "wechat:account:Alice"),
            settings.rank(forKey: "qq:account:Alice")
        )
    }
}
