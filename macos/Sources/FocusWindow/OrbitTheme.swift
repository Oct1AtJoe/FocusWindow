import AppKit
import CoreGraphics
import FocusWindowCore
import SwiftUI

public enum OrbitMetrics {
    public static let sideCollapsedWidth: CGFloat = 88
    public static let sideOpenWidth: CGFloat = 216
    public static let minRailHeight: CGFloat = 460
    public static let railInset: CGFloat = 8

    public static func railWidth(collapsed: Bool) -> CGFloat {
        collapsed ? sideCollapsedWidth : sideOpenWidth
    }

    public static func railCornerRadius(collapsed: Bool) -> CGFloat {
        collapsed ? 32 : 24
    }
}

public struct OrbitPalette: Sendable {
    public let frame: UInt32
    public let rail: UInt32
    public let ground: UInt32
    public let paper: UInt32
    public let muted: UInt32
    public let railHover: UInt32
    public let hover: UInt32
    public let ink: UInt32
    public let minor: UInt32
    public let railIcon: UInt32
    public let accent: UInt32
    public let onAccent: UInt32
    public let indicator: UInt32
    public let focus: UInt32
    public let badge: UInt32
    public let divider: UInt32
    public let danger: UInt32
    public let closeHover: UInt32
    public let isDark: Bool

    public static let tones: [UInt32] = [
        0x137956, 0x4764AA, 0xA75C3F, 0x9367AD, 0xA03963, 0x3D5363
    ]

    public static let light = OrbitPalette(
        frame: 0xE2EBFA,
        rail: 0xFFFFFF,
        ground: 0xF0F4FB,
        paper: 0xFFFFFF,
        muted: 0xE9EFF9,
        railHover: 0xE5EDFF,
        hover: 0xE4EDFF,
        ink: 0x1C2B4E,
        minor: 0x586987,
        railIcon: 0x455477,
        accent: 0x315ECA,
        onAccent: 0xFFFFFF,
        indicator: 0x3566D7,
        focus: 0x344FBB,
        badge: 0xC62948,
        divider: 0xDCE3F0,
        danger: 0xC62948,
        closeHover: 0xC52640,
        isDark: false
    )

    public static let dark = OrbitPalette(
        frame: 0x101010,
        rail: 0x292929,
        ground: 0x141414,
        paper: 0x242424,
        muted: 0x2A2A2A,
        railHover: 0x3B3B3B,
        hover: 0x343434,
        ink: 0xF2F2F2,
        minor: 0xBDBDBD,
        railIcon: 0xD0D0D0,
        accent: 0xAABFFF,
        onAccent: 0x171717,
        indicator: 0xAABFFF,
        focus: 0xAABFFF,
        badge: 0xCA244C,
        divider: 0x383838,
        danger: 0xFF9BAD,
        closeHover: 0xC52640,
        isDark: true
    )

    public static func resolved(theme: ThemeMode, systemIsDark: Bool) -> OrbitPalette {
        switch theme {
        case .light: return .light
        case .dark: return .dark
        case .system: return systemIsDark ? .dark : .light
        }
    }

    public static func toneColor(index: Int) -> Color {
        let count = tones.count
        let safe = ((index % count) + count) % count
        return Color(rgbHex: tones[safe])
    }
}

public extension Color {
    init(rgbHex: UInt32, alpha: Double = 1.0) {
        let r = Double((rgbHex >> 16) & 0xFF) / 255.0
        let g = Double((rgbHex >> 8) & 0xFF) / 255.0
        let b = Double(rgbHex & 0xFF) / 255.0
        self.init(.sRGB, red: r, green: g, blue: b, opacity: alpha)
    }
}

/// 解析官方 50×50 viewBox SVG Path（支持 M/m/L/l/H/h/V/v/C/c/S/s/Z/z），对齐 `src/ui.rs`。
enum SVGPathBuilder {
    static let wechatGreen = "M4.77,20.83c0,3.73,1.97,7.09,5.06,9.36,.25,.18,.41,.47,.41,.81,0,.11-.02,.21-.05,.32-.25,.93-.64,2.43-.66,2.5-.03,.12-.08,.24-.08,.36,0,.27,.22,.5,.49,.5,.11,0,.19-.04,.28-.09l3.21-1.88c.24-.14,.5-.23,.78-.23,.15,0,.29,.02,.43,.07,1.5,.44,3.11,.68,4.78,.68,8.09,0,14.65-5.54,14.65-12.38s-6.56-12.38-14.65-12.38S4.77,13.99,4.77,20.83"
    static let wechatWhite = "M20.82,30.03c0,5.7,5.46,10.31,12.2,10.31,1.39,0,2.74-.2,3.98-.57,.11-.03,.23-.05,.36-.05,.23,0,.45,.07,.65,.19l2.67,1.56c.07,.04,.15,.08,.23,.08,.22,0,.41-.18,.41-.41,0-.1-.04-.2-.07-.3-.02-.06-.34-1.3-.55-2.08-.02-.09-.04-.17-.04-.26,0-.28,.13-.52,.34-.67,2.57-1.89,4.22-4.69,4.22-7.79,0-5.7-5.46-10.31-12.2-10.31s-12.2,4.62-12.2,10.31"
    static let wechatEyesGray = "M35.59,26.88c0,.92,.73,1.66,1.63,1.66s1.63-.74,1.63-1.66-.73-1.66-1.63-1.66-1.63,.74-1.63,1.66M27.43,26.88c0,.92,.73,1.66,1.63,1.66s1.63-.74,1.63-1.66-.73-1.66-1.63-1.66-1.63,.74-1.63,1.66"
    static let wechatEyesGreen = "M16.48,16.85c0,1.1-.88,1.99-1.96,1.99s-1.96-.89-1.96-1.99,.88-1.99,1.96-1.99,1.96,.89,1.96,1.99M26.28,16.85c0,1.1-.88,1.99-1.96,1.99s-1.96-.89-1.96-1.99,.88-1.99,1.96-1.99,1.96,.89,1.96,1.99"

    static let qqLayers: [(UInt32, String)] = [
        (0xFAAB07, "M25,43.86c-3.36,0-6.45-1.13-8.44-2.81-1.01,.3-2.3,.79-3.12,1.39-.7,.51-.61,1.04-.48,1.25,.55,.93,9.47,.59,12.04,.3v-.14Zm0,0c3.36,0,6.45-1.13,8.44-2.81,1.01,.3,2.3,.79,3.12,1.39,.7,.51,.61,1.04,.48,1.25-.55,.93-9.47,.59-12.04,.3v-.14Z"),
        (0x000000, "M25.02,23.7c5.55-.04,10.01-1.11,11.52-1.53,.36-.1,.55-.27,.55-.27,0-.05,.02-.9,.02-1.34,0-7.42-3.5-14.87-12.11-14.87-8.61,0-12.11,7.45-12.11,14.87,0,.44,.02,1.29,.02,1.34,0,0,.16,.17,.44,.25,1.39,.39,5.93,1.52,11.62,1.56h.04Zm15.09,6.18c-.34-1.11-.81-2.4-1.29-3.64,0,0-.27-.03-.41,0-4.27,1.24-9.45,2.03-13.39,1.98h-.04c-3.92,.05-9.06-.73-13.32-1.96-.16-.05-.48-.03-.48-.03-.48,1.24-.95,2.53-1.29,3.64-1.64,5.28-1.11,7.47-.71,7.52,.87,.11,3.38-3.98,3.38-3.98,0,4.15,3.75,10.52,12.32,10.58h.23c8.58-.06,12.32-6.43,12.32-10.58,0,0,2.51,4.08,3.38,3.98,.4-.05,.94-2.24-.71-7.52"),
        (0xFFFFFF, "M21.94,16.65c-1.17,.05-2.17-1.28-2.23-2.97-.06-1.69,.83-3.11,2-3.16,1.17-.05,2.16,1.28,2.23,2.97,.06,1.69-.83,3.11-2,3.16m8.36-2.97c-.06,1.69-1.06,3.02-2.23,2.97-1.17-.05-2.06-1.47-2-3.16,.06-1.69,1.06-3.02,2.23-2.97,1.17,.05,2.06,1.47,2,3.16"),
        (0xFAAB07, "M32.37,19.04c-.31-.69-3.46-1.46-7.35-1.46h-.04c-3.89,0-7.03,.77-7.35,1.46-.01,.03-.02,.06-.02,.1,0,.05,.02,.09,.04,.13,.26,.38,3.75,2.28,7.33,2.28h.04c3.57,0,7.06-1.89,7.33-2.28,.03-.04,.04-.09,.04-.13,0-.03,0-.07-.02-.1"),
        (0x000000, "M23.37,13.7c.05,.67-.31,1.26-.82,1.33-.51,.06-.96-.42-1.01-1.09-.05-.67,.31-1.26,.82-1.33,.51-.07,.96,.42,1.01,1.09m3.21,.22c.1-.18,.81-1.16,2.26-.8,.38,.09,.56,.23,.6,.28,.06,.08,.07,.19,.01,.35-.11,.3-.34,.29-.47,.23-.08-.04-1.1-.71-2.03,.29-.06,.07-.18,.09-.29,.01-.11-.08-.15-.25-.09-.37"),
        (0xFFFFFF, "M25.02,27.99h-.04c-2.68,.03-5.94-.32-9.09-.94-.27,1.56-.43,3.52-.29,5.86,.35,5.92,3.87,9.63,9.29,9.69h.22c5.42-.05,8.94-3.77,9.29-9.69,.14-2.34-.02-4.3-.29-5.87-3.15,.62-6.4,.98-9.09,.94"),
        (0xEB1923, "M17.38,27.49v5.82s2.67,.54,5.34,.17v-5.37c-1.69-.1-3.52-.31-5.34-.62"),
        (0xEB1923, "M37.09,21.9s-5.19,1.64-12.07,1.68h-.04c-6.87-.05-12.05-1.68-12.07-1.68l-1.74,4.34c4.35,1.31,9.73,2.15,13.8,2.11h.04c4.07,.05,9.46-.8,13.8-2.11l-1.74-4.34Z")
    ]

    static func path(from d: String, in rect: CGRect, viewBox: CGFloat = 50.0) -> Path {
        let bytes = Array(d.utf8)
        var i = 0
        let sx = rect.width / viewBox
        let sy = rect.height / viewBox

        func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: rect.minX + x * sx, y: rect.minY + y * sy)
        }

        func skipSep() {
            while i < bytes.count {
                let b = bytes[i]
                if b == 32 || b == 9 || b == 10 || b == 13 || b == 44 {
                    i += 1
                } else {
                    break
                }
            }
        }

        func readNum() -> CGFloat? {
            skipSep()
            let start = i
            if i < bytes.count && (bytes[i] == 43 || bytes[i] == 45) {
                i += 1
            }
            var hasDigits = false
            while i < bytes.count && bytes[i] >= 48 && bytes[i] <= 57 {
                hasDigits = true
                i += 1
            }
            if i < bytes.count && bytes[i] == 46 {
                i += 1
                while i < bytes.count && bytes[i] >= 48 && bytes[i] <= 57 {
                    hasDigits = true
                    i += 1
                }
            }
            guard hasDigits else {
                i = start
                return nil
            }
            let slice = String(decoding: bytes[start..<i], as: UTF8.self)
            guard let val = Double(slice) else { return nil }
            return CGFloat(val)
        }

        var path = Path()
        var cmd: UInt8 = 0
        var prevCmd: UInt8 = 0
        var cx: CGFloat = 0
        var cy: CGFloat = 0
        var startX: CGFloat = 0
        var startY: CGFloat = 0
        var lastCP2X: CGFloat = 0
        var lastCP2Y: CGFloat = 0
        var open = false

        while true {
            skipSep()
            if i >= bytes.count { break }
            let b = bytes[i]
            if (b >= 65 && b <= 90) || (b >= 97 && b <= 122) {
                cmd = b
                i += 1
            } else if cmd == 0 {
                break
            }

            switch cmd {
            case 77, 109: // M / m
                guard let x = readNum(), let y = readNum() else { return path }
                if open { path.closeSubpath() }
                if cmd == 109 {
                    cx += x
                    cy += y
                } else {
                    cx = x
                    cy = y
                }
                startX = cx
                startY = cy
                path.move(to: pt(cx, cy))
                open = true
                prevCmd = cmd
                cmd = (cmd == 109) ? 108 : 76 // l / L
            case 76, 108: // L / l
                guard let x = readNum(), let y = readNum() else { return path }
                if cmd == 108 {
                    cx += x
                    cy += y
                } else {
                    cx = x
                    cy = y
                }
                path.addLine(to: pt(cx, cy))
                prevCmd = cmd
            case 72, 104: // H / h
                guard let x = readNum() else { return path }
                cx = (cmd == 104) ? cx + x : x
                path.addLine(to: pt(cx, cy))
                prevCmd = cmd
            case 86, 118: // V / v
                guard let y = readNum() else { return path }
                cy = (cmd == 118) ? cy + y : y
                path.addLine(to: pt(cx, cy))
                prevCmd = cmd
            case 67, 99: // C / c
                guard let x1 = readNum(), let y1 = readNum(),
                      let x2 = readNum(), let y2 = readNum(),
                      let x = readNum(), let y = readNum() else { return path }
                let ax1 = (cmd == 99) ? cx + x1 : x1
                let ay1 = (cmd == 99) ? cy + y1 : y1
                let ax2 = (cmd == 99) ? cx + x2 : x2
                let ay2 = (cmd == 99) ? cy + y2 : y2
                let ax = (cmd == 99) ? cx + x : x
                let ay = (cmd == 99) ? cy + y : y
                path.addCurve(to: pt(ax, ay), control1: pt(ax1, ay1), control2: pt(ax2, ay2))
                lastCP2X = ax2
                lastCP2Y = ay2
                cx = ax
                cy = ay
                prevCmd = cmd
            case 83, 115: // S / s
                guard let x2 = readNum(), let y2 = readNum(),
                      let x = readNum(), let y = readNum() else { return path }
                let reflect = (prevCmd == 67 || prevCmd == 99 || prevCmd == 83 || prevCmd == 115)
                let ax1 = reflect ? (2 * cx - lastCP2X) : cx
                let ay1 = reflect ? (2 * cy - lastCP2Y) : cy
                let ax2 = (cmd == 115) ? cx + x2 : x2
                let ay2 = (cmd == 115) ? cy + y2 : y2
                let ax = (cmd == 115) ? cx + x : x
                let ay = (cmd == 115) ? cy + y : y
                path.addCurve(to: pt(ax, ay), control1: pt(ax1, ay1), control2: pt(ax2, ay2))
                lastCP2X = ax2
                lastCP2Y = ay2
                cx = ax
                cy = ay
                prevCmd = cmd
            case 90, 122: // Z / z
                if open {
                    path.closeSubpath()
                    open = false
                }
                cx = startX
                cy = startY
                prevCmd = cmd
                cmd = 0
            default:
                return path
            }
        }

        if open {
            path.closeSubpath()
        }
        return path
    }
}

public struct PlatformVectorIcon: View {
    public let kind: ClientKind
    public let size: CGFloat

    public init(kind: ClientKind, size: CGFloat) {
        self.kind = kind
        self.size = size
    }

    public var body: some View {
        Canvas { context, canvasSize in
            let rect = CGRect(origin: .zero, size: canvasSize)
            switch kind {
            case .wechat:
                let greenPath = SVGPathBuilder.path(from: SVGPathBuilder.wechatGreen, in: rect)
                let greenGradient = Gradient(stops: [
                    .init(color: Color(rgbHex: 0x05CD66), location: 0.06),
                    .init(color: Color(rgbHex: 0x0DD068), location: 0.22),
                    .init(color: Color(rgbHex: 0x26DA6F), location: 0.48),
                    .init(color: Color(rgbHex: 0x4DEA7A), location: 0.81),
                    .init(color: Color(rgbHex: 0x61F380), location: 0.95)
                ])
                context.fill(
                    greenPath,
                    with: .linearGradient(
                        greenGradient,
                        startPoint: CGPoint(x: rect.width * 19.42 / 50, y: rect.height * 34.67 / 50),
                        endPoint: CGPoint(x: rect.width * 19.42 / 50, y: rect.height * 8.45 / 50)
                    )
                )

                let whitePath = SVGPathBuilder.path(from: SVGPathBuilder.wechatWhite, in: rect)
                let whiteGradient = Gradient(stops: [
                    .init(color: Color(rgbHex: 0xD9D9D9), location: 0.08),
                    .init(color: Color(rgbHex: 0xF0F0F0), location: 1.0)
                ])
                context.fill(
                    whitePath,
                    with: .linearGradient(
                        whiteGradient,
                        startPoint: CGPoint(x: rect.width * 33.03 / 50, y: rect.height * 41.55 / 50),
                        endPoint: CGPoint(x: rect.width * 33.03 / 50, y: rect.height * 19.71 / 50)
                    )
                )

                context.fill(
                    SVGPathBuilder.path(from: SVGPathBuilder.wechatEyesGray, in: rect),
                    with: .color(Color(rgbHex: 0x737373))
                )
                context.fill(
                    SVGPathBuilder.path(from: SVGPathBuilder.wechatEyesGreen, in: rect),
                    with: .color(Color(rgbHex: 0xFFFFFF))
                )

            case .qq:
                for (hex, d) in SVGPathBuilder.qqLayers {
                    context.fill(
                        SVGPathBuilder.path(from: d, in: rect),
                        with: .color(Color(rgbHex: hex))
                    )
                }
            }
        }
        .frame(width: size, height: size)
    }
}
