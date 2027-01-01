import Foundation

struct User: Codable, Sendable, Equatable {
    let id: String
    let email: String
    let name: String?
}

struct AuthResponse: Codable, Sendable {
    let ok: Bool
    let user: User
    let token: String
}

struct MeResponse: Codable, Sendable {
    let user: User
}

struct ScheduleRule: Codable, Sendable, Hashable, Identifiable {
    var id: String { "\(day)-\(start)-\(end)" }
    var day: Int
    var start: String
    var end: String

    enum CodingKeys: String, CodingKey {
        case day, start, end
    }
}

struct SharedUser: Codable, Sendable, Identifiable, Equatable {
    var id: String { userId }
    let userId: String
    let email: String
    let name: String?
    let role: String // "viewer" | "controller"
    let addedAt: String
}

struct Device: Codable, Sendable, Identifiable, Equatable {
    let id: String
    let deviceId: String
    let ownerId: String
    let ownerEmail: String?
    let ownerName: String?
    let name: String
    let claimCode: String?
    let wifiConfigCode: String?
    let apSsid: String?
    let createdAt: String
    let alarmed: Bool
    let timezoneOffsetMinutes: Int
    let scheduleRules: [ScheduleRule]
    let tempOverrideUntil: String?
    let tempOverrideAlarmed: Bool?
    let lastSeenAt: String?
    let currentlyAlarmed: Bool
    let online: Bool
    let role: String // "owner" | "controller" | "viewer"
    let sharedWith: [SharedUser]

    enum CodingKeys: String, CodingKey {
        case id = "_id"
        case deviceId, ownerId, ownerEmail, ownerName, name, claimCode, wifiConfigCode, apSsid, createdAt
        case alarmed, timezoneOffsetMinutes, scheduleRules
        case tempOverrideUntil, tempOverrideAlarmed, lastSeenAt
        case currentlyAlarmed, online, role, sharedWith
    }

    var isOwner: Bool { role == "owner" }
    var canControl: Bool { role == "owner" || role == "controller" }

    var resolvedApSsid: String {
        if let apSsid, !apSsid.isEmpty { return apSsid }
        return Self.deriveApSsid(from: deviceId)
    }

    static func deriveApSsid(from deviceId: String) -> String {
        var raw = deviceId.trimmingCharacters(in: .whitespacesAndNewlines)
        if raw.lowercased().hasPrefix("esp32-") {
            raw = String(raw.dropFirst(6))
        }
        let cleaned = raw
            .unicodeScalars
            .filter { ($0.value >= 48 && $0.value <= 57) || ($0.value >= 65 && $0.value <= 90) || ($0.value >= 97 && $0.value <= 122) }
            .map { Character($0) }
        let upper = String(cleaned).uppercased()
        if upper.isEmpty { return "SmartDoor-0000" }
        let suffix = upper.count >= 4 ? String(upper.suffix(4)) : upper
        return "SmartDoor-\(suffix)"
    }

    var hasActiveOverride: Bool {
        guard let until = tempOverrideUntil, let date = DateFormatting.parseISO(until) else {
            return false
        }
        return date > Date()
    }
}

struct CreateDeviceResponse: Codable, Sendable {
    let claimCode: String
    let deviceObjectId: String
}

struct RotateWifiCodeResponse: Codable, Sendable {
    let ok: Bool
    let wifiConfigCode: String
}

struct CachedWifiCode: Codable, Sendable, Identifiable, Equatable {
    let id: String
    let deviceId: String
    let name: String
    let apSsid: String
    let wifiConfigCode: String
}

struct DoorLog: Codable, Sendable, Identifiable, Equatable {
    let id: String
    let time: String
    let event: String
    let alarm: Bool
    let deviceId: String
    let deviceName: String
    let deviceRole: String

    enum CodingKeys: String, CodingKey {
        case id = "_id"
        case time, event, alarm, deviceId, deviceName, deviceRole
    }

    var eventLabel: String {
        switch event {
        case "DOOR_OPEN": return "Door opened"
        case "DOOR_CLOSE": return "Door closed"
        case "LOCK_OPEN": return "Lock unlocked (remote)"
        case "LOCK_CLOSE": return "Lock locked (remote)"
        case "SYSTEM_ON": return "System alarmed"
        case "SYSTEM_OFF": return "System disalarmed"
        case "WIFI_CHANGED": return "WiFi network changed"
        case "WIFI_AUTH_FAILED": return "Failed WiFi verification code attempts"
        case "FACTORY_RESET": return "Physical factory reset (BOOT button)"
        default: return event
        }
    }
}

struct LogsResponse: Codable, Sendable {
    let logs: [DoorLog]
    let total: Int
    let page: Int
    let pageSize: Int
}

struct TestPushResponse: Codable, Sendable {
    let ok: Bool
    let wsDelivered: Int
}

struct ApiErrorResponse: Codable, Sendable {
    let error: String?
}

struct WsIncomingMessage: Codable, Sendable {
    let type: String
    let id: String?
    let kind: String?
    let title: String?
    let body: String?
    let deviceId: String?
    let deviceName: String?
    let time: String?
    let code: String?
    let error: String?
}

enum DateFormatting {
    static func parseISO(_ value: String) -> Date? {
        let withFrac = ISO8601DateFormatter()
        withFrac.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let d = withFrac.date(from: value) { return d }
        let plain = ISO8601DateFormatter()
        plain.formatOptions = [.withInternetDateTime]
        return plain.date(from: value)
    }

    static func shortLocal(_ iso: String) -> String {
        guard let date = parseISO(iso) else { return iso }
        let f = DateFormatter()
        f.dateStyle = .short
        f.timeStyle = .short
        return f.string(from: date)
    }

    static func isoString(_ date: Date) -> String {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime]
        return f.string(from: date)
    }
}
