import Foundation

/// Response shapes for the datacenter JSON endpoints. Field names match what the
/// emulator returns (and the reconstructed real responses). Unknown fields are
/// ignored by JSONDecoder, so these stay forward-compatible.

public struct CreateAccountResponse: Decodable, Sendable {
    public let result: String
    public let hex_account_id: String?
    public let bz_v5_auth_token: String?
    public let hostGuid: String?
    public let region: String?
    public let reason: String?
}

public struct FguidsResponse: Decodable, Sendable {
    public let result: String
    public let fguids: [String]
}

public struct UploadResponse: Decodable, Sendable {
    public struct Stored: Decodable, Sendable {
        public let fguid: String
        public let sha1: String
        public let bytes: Int
    }
    public let result: String
    public let vault: String?
    public let numStored: Int
    public let stored: [Stored]
}

public struct InventoryItem: Decodable, Sendable {
    public let fguid: String
    public let sha1: String
    public let size: Int
    public let name: String
}

public struct InventoryResponse: Decodable, Sendable {
    public let result: String
    public let inventory: [InventoryItem]
}

public struct RestoreInfoResponse: Decodable, Sendable {
    public let result: String
    public let count: Int
    public let files: [InventoryItem]
}
