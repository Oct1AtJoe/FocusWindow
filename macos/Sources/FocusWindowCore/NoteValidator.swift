import Foundation

public enum NoteValidationError: Error, Equatable, LocalizedError, Sendable {
    case empty
    case tooLong(maxUTF16Units: Int)

    public var errorDescription: String? {
        switch self {
        case .empty:
            return "请填写账号备注"
        case .tooLong(let maxUnits):
            return "备注最多 \(maxUnits) 个字符"
        }
    }
}

public enum NoteValidator {
    public static let maxUTF16Units = 16

    /// 对齐 Windows `src/ui.rs::validate_note`：
    /// trim 后非空；新输入按 UTF-16 code unit 计数 `<= 16`；
    /// 旧配置中已超过 16 单元的长备注若未被改写则原值保留、不静默截断。
    public static func validate(original: String, candidate: String) throws -> String {
        let trimmed = candidate.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            throw NoteValidationError.empty
        }
        let originalTrimmed = original.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.utf16.count > maxUTF16Units && trimmed != originalTrimmed {
            throw NoteValidationError.tooLong(maxUTF16Units: maxUTF16Units)
        }
        return trimmed
    }
}
