import CoreGraphics
import Foundation

public struct SnapPlacement: Equatable, Sendable {
    public let railAXFrame: CGRect
    public let adjustedClientAXFrame: CGRect?

    public init(railAXFrame: CGRect, adjustedClientAXFrame: CGRect?) {
        self.railAXFrame = railAXFrame
        self.adjustedClientAXFrame = adjustedClientAXFrame
    }
}

public struct CoupledPlacement: Equatable, Sendable {
    public let railAXFrame: CGRect
    public let clientAXFrame: CGRect

    public init(railAXFrame: CGRect, clientAXFrame: CGRect) {
        self.railAXFrame = railAXFrame
        self.clientAXFrame = clientAXFrame
    }
}

public enum SnapGeometry {
    public static let minClientWidth: CGFloat = 540
    public static let minWindowHeight: CGFloat = 350

    /// AppKit 坐标系（主屏左下角原点，Y 向上） -> Accessibility / CoreGraphics 坐标系（主屏左上角原点，Y 向下）。
    public static func appKitToAX(_ rect: CGRect, primaryScreenHeight: CGFloat) -> CGRect {
        CGRect(
            x: rect.origin.x,
            y: primaryScreenHeight - (rect.origin.y + rect.size.height),
            width: rect.size.width,
            height: rect.size.height
        )
    }

    /// Accessibility / CoreGraphics 坐标系（主屏左上角原点，Y 向下） -> AppKit 坐标系（主屏左下角原点，Y 向上）。
    public static func axToAppKit(_ rect: CGRect, primaryScreenHeight: CGFloat) -> CGRect {
        CGRect(
            x: rect.origin.x,
            y: primaryScreenHeight - (rect.origin.y + rect.size.height),
            width: rect.size.width,
            height: rect.size.height
        )
    }

    /// 将矩形钳位在指定屏幕可见工作区（AX 坐标系）内。
    public static func clampToScreen(_ frame: CGRect, screenVisibleAXFrame screen: CGRect) -> CGRect {
        guard screen.width > 0, screen.height > 0 else {
            return frame
        }
        let width = min(frame.width, screen.width)
        let height = min(frame.height, screen.height)
        let maxX = max(screen.minX, screen.maxX - width)
        let maxY = max(screen.minY, screen.maxY - height)
        let x = min(max(frame.minX, screen.minX), maxX)
        let y = min(max(frame.minY, screen.minY), maxY)
        return CGRect(x: x, y: y, width: width, height: height)
    }

    /// 计算紧贴目标窗口左侧（间距 0、高度对齐）的侧栏位置。
    /// 若目标窗口左侧空间不足容纳侧栏，将目标窗口向右平移腾出侧栏宽度并在屏幕可见区钳位。
    public static func railFrameForClient(
        clientAXFrame: CGRect,
        railWidth: CGFloat,
        screenVisibleAXFrame screen: CGRect
    ) -> SnapPlacement {
        let clampedYAndHeight = clampVertical(
            minY: clientAXFrame.minY,
            height: clientAXFrame.height,
            screen: screen
        )
        let desiredRailX = clientAXFrame.minX - railWidth

        if desiredRailX >= screen.minX - 0.5
            && abs(clampedYAndHeight.minY - clientAXFrame.minY) <= 0.5
            && abs(clampedYAndHeight.height - clientAXFrame.height) <= 0.5 {
            let rail = CGRect(
                x: desiredRailX,
                y: clientAXFrame.minY,
                width: railWidth,
                height: clientAXFrame.height
            )
            return SnapPlacement(railAXFrame: rail, adjustedClientAXFrame: nil)
        }

        let railX = max(screen.minX, desiredRailX)
        let newClientX = railX + railWidth
        let availableClientW = max(minClientWidth, screen.maxX - newClientX)
        let adjustedClientW = min(clientAXFrame.width, availableClientW)
        let finalClientX: CGFloat
        let finalRailX: CGFloat

        if newClientX + adjustedClientW > screen.maxX && screen.width >= railWidth + adjustedClientW {
            finalClientX = screen.maxX - adjustedClientW
            finalRailX = max(screen.minX, finalClientX - railWidth)
        } else {
            finalRailX = railX
            finalClientX = newClientX
        }

        let railFrame = CGRect(
            x: finalRailX,
            y: clampedYAndHeight.minY,
            width: railWidth,
            height: clampedYAndHeight.height
        )
        let adjustedClient = CGRect(
            x: finalClientX,
            y: clampedYAndHeight.minY,
            width: adjustedClientW,
            height: clampedYAndHeight.height
        )
        let needsAdjust = !approxEqual(adjustedClient, clientAXFrame, tolerance: 0.5)
        return SnapPlacement(
            railAXFrame: railFrame,
            adjustedClientAXFrame: needsAdjust ? adjustedClient : nil
        )
    }

    /// 拖动、移动或展开/收起侧栏时，保持目标窗口紧贴侧栏右侧、顶边对齐且高度严格一致，不超出屏幕可见区。
    public static func clientFrameForRail(
        railAXFrame: CGRect,
        currentClientSize: CGSize,
        screenVisibleAXFrame screen: CGRect
    ) -> CoupledPlacement {
        let targetHeight = max(minWindowHeight, min(railAXFrame.height, screen.height))
        let vertical = clampVertical(minY: railAXFrame.minY, height: targetHeight, screen: screen)
        let railWidth = min(railAXFrame.width, screen.width)

        let maxClientWidthOnScreen = max(minClientWidth, screen.width - railWidth)
        let clientWidth = min(max(minClientWidth, currentClientSize.width), maxClientWidthOnScreen)

        let maxRailX = max(screen.minX, screen.maxX - railWidth - clientWidth)
        let railX = min(max(railAXFrame.minX, screen.minX), maxRailX)
        let clientX = railX + railWidth

        let finalRail = CGRect(x: railX, y: vertical.minY, width: railWidth, height: vertical.height)
        let finalClient = CGRect(x: clientX, y: vertical.minY, width: clientWidth, height: vertical.height)
        return CoupledPlacement(railAXFrame: finalRail, clientAXFrame: finalClient)
    }

    public static func approxEqual(_ lhs: CGRect, _ rhs: CGRect, tolerance: CGFloat = 2.0) -> Bool {
        abs(lhs.origin.x - rhs.origin.x) <= tolerance
            && abs(lhs.origin.y - rhs.origin.y) <= tolerance
            && abs(lhs.size.width - rhs.size.width) <= tolerance
            && abs(lhs.size.height - rhs.size.height) <= tolerance
    }

    private static func clampVertical(minY: CGFloat, height: CGFloat, screen: CGRect) -> (minY: CGFloat, height: CGFloat) {
        guard screen.height > 0 else {
            return (minY, height)
        }
        let clampedH = min(height, screen.height)
        let maxY = max(screen.minY, screen.maxY - clampedH)
        let clampedY = min(max(minY, screen.minY), maxY)
        return (clampedY, clampedH)
    }
}

/// 防止侧栏移动/缩放与外部窗口 AXMoved/AXResized 通知互推造成震荡死循环。
public struct SyncGuard: Sendable {
    private struct Entry: Sendable {
        let targetFrame: CGRect
        let expiresAt: TimeInterval
    }

    private var entries: [String: Entry] = [:]
    public var tolerance: CGFloat
    public var suppressDuration: TimeInterval

    public init(tolerance: CGFloat = 2.0, suppressDuration: TimeInterval = 0.25) {
        self.tolerance = tolerance
        self.suppressDuration = suppressDuration
    }

    public mutating func recordProgrammaticUpdate(
        windowID: String,
        targetFrame: CGRect,
        now: TimeInterval
    ) {
        entries[windowID] = Entry(targetFrame: targetFrame, expiresAt: now + suppressDuration)
    }

    public mutating func shouldIgnoreExternalEvent(
        windowID: String,
        observedFrame: CGRect,
        now: TimeInterval
    ) -> Bool {
        guard let entry = entries[windowID] else {
            return false
        }
        if now > entry.expiresAt {
            entries.removeValue(forKey: windowID)
            return false
        }
        // 完全命中预期帧或处于 AX 拆分下发（先更新 position 再更新 size）的中间态。
        let originMatches = abs(observedFrame.origin.x - entry.targetFrame.origin.x) <= tolerance
            && abs(observedFrame.origin.y - entry.targetFrame.origin.y) <= tolerance
        let sizeMatches = abs(observedFrame.size.width - entry.targetFrame.size.width) <= tolerance
            && abs(observedFrame.size.height - entry.targetFrame.size.height) <= tolerance
        if originMatches || sizeMatches {
            if originMatches && sizeMatches {
                entries.removeValue(forKey: windowID)
            }
            return true
        }
        // 用户主动大幅拖动窗口时立刻解除抑制。
        entries.removeValue(forKey: windowID)
        return false
    }

    public mutating func clear(windowID: String) {
        entries.removeValue(forKey: windowID)
    }

    public mutating func clearAll() {
        entries.removeAll()
    }
}
