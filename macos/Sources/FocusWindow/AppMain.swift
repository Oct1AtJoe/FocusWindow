import AppKit
import Darwin
import Foundation

@MainActor
private enum SingleInstanceGuard {
    private static var lockFD: Int32 = -1

    static func ensureSingleInstanceOrExit() {
        let currentPID = ProcessInfo.processInfo.processIdentifier
        if let bundleID = Bundle.main.bundleIdentifier, !bundleID.isEmpty {
            let others = NSRunningApplication.runningApplications(withBundleIdentifier: bundleID)
                .filter { $0.processIdentifier != currentPID && !$0.isTerminated }
            if let existing = others.first {
                if #available(macOS 14.0, *) {
                    existing.activate()
                } else {
                    existing.activate(options: [.activateIgnoringOtherApps])
                }
                exit(0)
            }
        }

        // 开发态裸二进制无 BundleID 时，使用 flock 文件锁避免重复启动。
        let fm = FileManager.default
        let supportDir = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/Application Support", isDirectory: true)
        let appDir = supportDir.appendingPathComponent("FocusWindow", isDirectory: true)
        try? fm.createDirectory(at: appDir, withIntermediateDirectories: true)
        let lockPath = appDir.appendingPathComponent(".instance.lock").path

        let fd = open(lockPath, O_CREAT | O_RDWR, S_IRUSR | S_IWUSR)
        if fd >= 0 {
            if flock(fd, LOCK_EX | LOCK_NB) != 0 {
                close(fd)
                exit(0)
            }
            lockFD = fd
        }
    }
}

@MainActor
@main
struct FocusWindowAppMain {
    static func main() {
        SingleInstanceGuard.ensureSingleInstanceOrExit()
        let app = NSApplication.shared
        let delegate = AppDelegate()
        app.delegate = delegate
        withExtendedLifetime(delegate) {
            app.run()
        }
    }
}
