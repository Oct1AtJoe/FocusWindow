import FocusWindowCore
import XCTest

final class TitleParserTests: XCTestCase {
    func testWeChatValidTitles() {
        let cases: [(String, Int)] = [
            ("微信", 0),
            ("WeChat", 0),
            ("Weixin", 0),
            ("[18] 微信", 18),
            ("WeChat (3)", 3),
            ("微信（99+）", 99),
            ("【6】Weixin", 6),
            ("  微信 (12) ", 12)
        ]

        for (title, expected) in cases {
            XCTAssertEqual(TitleParser.parseTitle(kind: .wechat, title: title), expected, "title: \(title)")
            XCTAssertNil(TitleParser.parseTitle(kind: .qq, title: title), "QQ should reject: \(title)")
        }
    }

    func testWeChatRejectedTitles() {
        let rejected = [
            "",
            "   ",
            "微信登录",
            "WeChat Login",
            "文件传输助手",
            "微信读书",
            "微信(1) 来信",
            "微信 (x)",
            "微信 (2++)",
            "微信 (99999999999)"
        ]
        for title in rejected {
            XCTAssertNil(TitleParser.parseTitle(kind: .wechat, title: title), "WeChat should reject: \(title)")
        }
    }

    func testQQValidTitles() {
        let cases: [(String, Int)] = [
            ("QQ", 0),
            ("qq", 0),
            ("[7] QQ", 7),
            ("QQ (99+)", 99),
            ("（4）QQ", 4),
            ("【15】QQ", 15)
        ]
        for (title, expected) in cases {
            XCTAssertEqual(TitleParser.parseTitle(kind: .qq, title: title), expected, "title: \(title)")
            XCTAssertNil(TitleParser.parseTitle(kind: .wechat, title: title), "WeChat should reject: \(title)")
        }
    }

    func testQQRejectedTitles() {
        let rejected = [
            "QQ 登录",
            "QQ音乐",
            "QQ (1) 设置",
            "QQ浏览器",
            "QQ (x)",
            "QQ (2++)",
            "QQ (99999999999)"
        ]
        for title in rejected {
            XCTAssertNil(TitleParser.parseTitle(kind: .qq, title: title), "QQ should reject: \(title)")
        }
    }

    func testDockBadgeParsing() {
        XCTAssertEqual(TitleParser.parseDockBadge(nil), 0)
        XCTAssertEqual(TitleParser.parseDockBadge(""), 0)
        XCTAssertEqual(TitleParser.parseDockBadge("3"), 3)
        XCTAssertEqual(TitleParser.parseDockBadge("99+"), 99)
        XCTAssertEqual(TitleParser.parseDockBadge("99++"), 0)
        XCTAssertEqual(TitleParser.parseDockBadge("•"), 0)
        XCTAssertEqual(TitleParser.parseDockBadge("99999999999"), 0)
    }

    func testClientKindBundleIdentifiers() {
        XCTAssertEqual(ClientKind.from(bundleIdentifier: "com.tencent.xinWeChat"), .wechat)
        XCTAssertEqual(ClientKind.from(bundleIdentifier: "com.tencent.xinwechat"), .wechat)
        XCTAssertEqual(ClientKind.from(bundleIdentifier: "com.tencent.qq"), .qq)
        XCTAssertNil(ClientKind.from(bundleIdentifier: "com.apple.Safari"))
    }
}
