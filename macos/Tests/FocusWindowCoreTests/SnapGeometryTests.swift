import CoreGraphics
import FocusWindowCore
import XCTest

final class SnapGeometryTests: XCTestCase {
    func testAppKitAndAXRoundTripOnPrimaryAndSecondaryScreens() {
        let primaryHeight: CGFloat = 1080

        // 主屏窗口：AX (200, 100, 800, 600) <-> AppKit (200, 380, 800, 600)
        let primaryAX = CGRect(x: 200, y: 100, width: 800, height: 600)
        let primaryAppKit = SnapGeometry.axToAppKit(primaryAX, primaryScreenHeight: primaryHeight)
        XCTAssertEqual(primaryAppKit, CGRect(x: 200, y: 380, width: 800, height: 600))
        XCTAssertEqual(SnapGeometry.appKitToAX(primaryAppKit, primaryScreenHeight: primaryHeight), primaryAX)

        // 上方副屏：AppKit y = 1080..2160，贴顶窗口 (100, 1960, 500, 200) -> AX y = -1080
        let upperAppKit = CGRect(x: 100, y: 1960, width: 500, height: 200)
        let upperAX = SnapGeometry.appKitToAX(upperAppKit, primaryScreenHeight: primaryHeight)
        XCTAssertEqual(upperAX, CGRect(x: 100, y: -1080, width: 500, height: 200))
        XCTAssertEqual(SnapGeometry.axToAppKit(upperAX, primaryScreenHeight: primaryHeight), upperAppKit)

        // 右侧副屏：x = 1920..3840
        let rightAX = CGRect(x: 2100, y: 50, width: 900, height: 700)
        let rightAppKit = SnapGeometry.axToAppKit(rightAX, primaryScreenHeight: primaryHeight)
        XCTAssertEqual(SnapGeometry.appKitToAX(rightAppKit, primaryScreenHeight: primaryHeight), rightAX)
    }

    func testRailSnapsFlushToLeftWhenSpaceIsSufficient() {
        let screen = CGRect(x: 0, y: 25, width: 1440, height: 875)
        let client = CGRect(x: 300, y: 100, width: 900, height: 680)
        let placement = SnapGeometry.railFrameForClient(
            clientAXFrame: client,
            railWidth: 88,
            screenVisibleAXFrame: screen
        )

        XCTAssertEqual(placement.railAXFrame, CGRect(x: 212, y: 100, width: 88, height: 680))
        XCTAssertNil(placement.adjustedClientAXFrame)
    }

    func testRailPushesClientRightWhenLeftSpaceIsInsufficient() {
        let screen = CGRect(x: 0, y: 25, width: 1440, height: 875)
        let client = CGRect(x: 20, y: 100, width: 900, height: 680)
        let placement = SnapGeometry.railFrameForClient(
            clientAXFrame: client,
            railWidth: 216,
            screenVisibleAXFrame: screen
        )

        XCTAssertEqual(placement.railAXFrame, CGRect(x: 0, y: 100, width: 216, height: 680))
        XCTAssertEqual(placement.adjustedClientAXFrame, CGRect(x: 216, y: 100, width: 900, height: 680))
    }

    func testRailAndClientStayClampedInsideNarrowScreen() {
        let screen = CGRect(x: 0, y: 25, width: 1000, height: 700)
        let client = CGRect(x: 10, y: 50, width: 950, height: 650)
        let placement = SnapGeometry.railFrameForClient(
            clientAXFrame: client,
            railWidth: 216,
            screenVisibleAXFrame: screen
        )

        XCTAssertEqual(placement.railAXFrame.minX, 0)
        XCTAssertEqual(placement.railAXFrame.width, 216)
        guard let adjusted = placement.adjustedClientAXFrame else {
            return XCTFail("Expected client to be shifted and shrunk to fit visible screen")
        }
        XCTAssertEqual(adjusted.minX, 216)
        XCTAssertLessThanOrEqual(adjusted.maxX, screen.maxX)
        XCTAssertEqual(adjusted.height, placement.railAXFrame.height)
    }

    func testClientFrameFollowsRailMoveAndCollapseExpand() {
        let screen = CGRect(x: 0, y: 25, width: 1440, height: 875)
        let rail = CGRect(x: 120, y: 80, width: 216, height: 700)
        let coupled = SnapGeometry.clientFrameForRail(
            railAXFrame: rail,
            currentClientSize: CGSize(width: 850, height: 600),
            screenVisibleAXFrame: screen
        )

        XCTAssertEqual(coupled.railAXFrame, CGRect(x: 120, y: 80, width: 216, height: 700))
        XCTAssertEqual(coupled.clientAXFrame, CGRect(x: 336, y: 80, width: 850, height: 700))

        // 拖到屏幕极右端时自动回拉组合使窗口不出界
        let farRightRail = CGRect(x: 1300, y: 80, width: 216, height: 700)
        let clamped = SnapGeometry.clientFrameForRail(
            railAXFrame: farRightRail,
            currentClientSize: CGSize(width: 850, height: 700),
            screenVisibleAXFrame: screen
        )
        XCTAssertLessThanOrEqual(clamped.clientAXFrame.maxX, screen.maxX)
        XCTAssertEqual(clamped.clientAXFrame.minX, clamped.railAXFrame.maxX)
    }

    func testClampToScreenHandlesDisconnectedMonitorRect() {
        let screen = CGRect(x: 0, y: 25, width: 1440, height: 875)
        let offscreen = CGRect(x: 2400, y: -300, width: 216, height: 600)
        let clamped = SnapGeometry.clampToScreen(offscreen, screenVisibleAXFrame: screen)
        XCTAssertEqual(clamped, CGRect(x: 1224, y: 25, width: 216, height: 600))
    }

    func testSyncGuardSuppressesProgrammaticEchoAndAllowsUserDrag() {
        var guardState = SyncGuard(tolerance: 2.0, suppressDuration: 0.25)
        let target = CGRect(x: 300, y: 100, width: 900, height: 680)
        guardState.recordProgrammaticUpdate(windowID: "wx-1", targetFrame: target, now: 10.0)

        // 中间态：位置先到位、尺寸尚未更新 -> 抑制
        let midFrame = CGRect(x: 301, y: 100, width: 850, height: 650)
        XCTAssertTrue(guardState.shouldIgnoreExternalEvent(windowID: "wx-1", observedFrame: midFrame, now: 10.05))

        // 完全命中预期帧 -> 抑制并消费记录
        XCTAssertTrue(guardState.shouldIgnoreExternalEvent(windowID: "wx-1", observedFrame: target, now: 10.10))

        // 消费后再次移动 -> 不抑制
        XCTAssertFalse(guardState.shouldIgnoreExternalEvent(windowID: "wx-1", observedFrame: target, now: 10.12))

        // 超时后自动失效
        guardState.recordProgrammaticUpdate(windowID: "wx-2", targetFrame: target, now: 20.0)
        XCTAssertFalse(guardState.shouldIgnoreExternalEvent(windowID: "wx-2", observedFrame: target, now: 20.50))

        // 用户大幅主动拖动 -> 立刻放行
        guardState.recordProgrammaticUpdate(windowID: "wx-3", targetFrame: target, now: 30.0)
        let userDragged = CGRect(x: 520, y: 260, width: 760, height: 500)
        XCTAssertFalse(guardState.shouldIgnoreExternalEvent(windowID: "wx-3", observedFrame: userDragged, now: 30.05))
    }
}
