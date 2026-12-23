import FocusWindowCore
import XCTest

final class NoteValidatorTests: XCTestCase {
    func testRejectsEmptyOrWhitespace() {
        XCTAssertThrowsError(try NoteValidator.validate(original: "", candidate: "")) { error in
            XCTAssertEqual(error as? NoteValidationError, .empty)
        }
        XCTAssertThrowsError(try NoteValidator.validate(original: "旧名", candidate: "   \n\t  ")) { error in
            XCTAssertEqual(error as? NoteValidationError, .empty)
        }
    }

    func testTrimsAndAcceptsExact16UTF16Units() throws {
        XCTAssertEqual(try NoteValidator.validate(original: "", candidate: " 工作微信 "), "工作微信")

        let exact16 = "一二三四五六七八九十一二三四五六"
        XCTAssertEqual(exact16.utf16.count, 16)
        XCTAssertEqual(try NoteValidator.validate(original: "", candidate: exact16), exact16)
    }

    func testRejectsOver16UTF16UnitsIncludingEmojiSurrogatePairs() {
        let over16 = "一二三四五六七八九十一二三四五六七"
        XCTAssertEqual(over16.utf16.count, 17)
        XCTAssertThrowsError(try NoteValidator.validate(original: "旧名", candidate: over16)) { error in
            XCTAssertEqual(error as? NoteValidationError, .tooLong(maxUTF16Units: 16))
        }

        // 每个 emoji 占 2 个 UTF-16 code units，9 个 emoji = 18 UTF-16 units -> 应拒绝
        let nineEmojis = String(repeating: "😀", count: 9)
        XCTAssertEqual(nineEmojis.utf16.count, 18)
        XCTAssertThrowsError(try NoteValidator.validate(original: "", candidate: nineEmojis)) { error in
            XCTAssertEqual(error as? NoteValidationError, .tooLong(maxUTF16Units: 16))
        }

        // 8 个 emoji = 16 UTF-16 units -> 应允许
        let eightEmojis = String(repeating: "😀", count: 8)
        XCTAssertEqual(eightEmojis.utf16.count, 16)
        XCTAssertEqual(try? NoteValidator.validate(original: "", candidate: eightEmojis), eightEmojis)
    }

    func testLegacyLongNotePreservedWhenUnchanged() throws {
        let legacyLong = "这是一个超过十六个字符的旧版超长备注名称"
        XCTAssertGreaterThan(legacyLong.utf16.count, 16)

        // 未改写旧长备注时保留原值、不静默截断
        XCTAssertEqual(try NoteValidator.validate(original: legacyLong, candidate: "  \(legacyLong)  "), legacyLong)

        // 一旦改写为另一个超长值则拒绝
        let modifiedLong = legacyLong + "2"
        XCTAssertThrowsError(try NoteValidator.validate(original: legacyLong, candidate: modifiedLong)) { error in
            XCTAssertEqual(error as? NoteValidationError, .tooLong(maxUTF16Units: 16))
        }
    }

    func testNoteInitialMatchesWindowsRules() {
        XCTAssertEqual(ManagedWindow.noteInitial("Oct1AtJoe"), "O")
        XCTAssertEqual(ManagedWindow.noteInitial("alice"), "A")
        XCTAssertEqual(ManagedWindow.noteInitial("工作微信"), "工")
        XCTAssertEqual(ManagedWindow.noteInitial("  主号 "), "主")
        XCTAssertEqual(ManagedWindow.noteInitial("   "), "")
    }
}
