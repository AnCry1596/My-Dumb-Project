import Foundation

struct APIError: LocalizedError, Sendable {
    let statusCode: Int
    let message: String
    var errorDescription: String? { message }
}

final class SmartDoorAPI: Sendable {
    private let session: URLSession

    init() {
        let cfg = URLSessionConfiguration.default
        cfg.timeoutIntervalForRequest = 15
        cfg.timeoutIntervalForResource = 30
        self.session = URLSession(configuration: cfg)
    }

    private func send(
        baseURL: String,
        token: String?,
        method: String,
        path: String,
        body: Data? = nil
    ) async throws -> Data {
        guard let url = URL(string: "\(baseURL)\(path)") else {
            throw APIError(statusCode: 0, message: "Invalid server URL")
        }
        var req = URLRequest(url: url)
        req.httpMethod = method
        req.cachePolicy = .reloadIgnoringLocalCacheData
        if let token, !token.isEmpty {
            req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
        if let body {
            req.httpBody = body
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }

        let (data, response) = try await session.data(for: req)
        guard let http = response as? HTTPURLResponse else {
            throw APIError(statusCode: 0, message: "Invalid server response")
        }
        if !(200..<300).contains(http.statusCode) {
            let parsed = try? JSONDecoder().decode(ApiErrorResponse.self, from: data)
            throw APIError(
                statusCode: http.statusCode,
                message: parsed?.error ?? "HTTP \(http.statusCode)"
            )
        }
        return data
    }

    func login(baseURL: String, email: String, password: String) async throws -> AuthResponse {
        let body = try JSONSerialization.data(withJSONObject: [
            "email": email.trimmingCharacters(in: .whitespacesAndNewlines),
            "password": password,
        ])
        let data = try await send(baseURL: baseURL, token: nil, method: "POST", path: "/api/auth/login", body: body)
        return try JSONDecoder().decode(AuthResponse.self, from: data)
    }

    func signup(baseURL: String, email: String, password: String, name: String) async throws -> AuthResponse {
        var payload: [String: Any] = [
            "email": email.trimmingCharacters(in: .whitespacesAndNewlines),
            "password": password,
        ]
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedName.isEmpty { payload["name"] = trimmedName }
        let body = try JSONSerialization.data(withJSONObject: payload)
        let data = try await send(baseURL: baseURL, token: nil, method: "POST", path: "/api/auth/signup", body: body)
        return try JSONDecoder().decode(AuthResponse.self, from: data)
    }

    func me(baseURL: String, token: String) async throws -> User {
        let data = try await send(baseURL: baseURL, token: token, method: "GET", path: "/api/auth/me")
        return try JSONDecoder().decode(MeResponse.self, from: data).user
    }

    func listLogs(baseURL: String, token: String, page: Int = 1, pageSize: Int = 25) async throws -> LogsResponse {
        let data = try await send(
            baseURL: baseURL,
            token: token,
            method: "GET",
            path: "/api/logs?page=\(page)&pageSize=\(pageSize)"
        )
        return try JSONDecoder().decode(LogsResponse.self, from: data)
    }

    func listDevices(baseURL: String, token: String) async throws -> [Device] {
        let data = try await send(baseURL: baseURL, token: token, method: "GET", path: "/api/devices")
        return try JSONDecoder().decode([Device].self, from: data)
    }

    func createDevice(baseURL: String, token: String, name: String) async throws -> CreateDeviceResponse {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let body = try JSONSerialization.data(withJSONObject: [
            "name": trimmed.isEmpty ? "New device" : trimmed,
        ])
        let data = try await send(baseURL: baseURL, token: token, method: "POST", path: "/api/devices", body: body)
        return try JSONDecoder().decode(CreateDeviceResponse.self, from: data)
    }

    func renameDevice(baseURL: String, token: String, id: String, name: String) async throws {
        let body = try JSONSerialization.data(withJSONObject: ["name": name.trimmingCharacters(in: .whitespacesAndNewlines)])
        _ = try await send(baseURL: baseURL, token: token, method: "PATCH", path: "/api/devices/\(id)", body: body)
    }

    func setAlarmed(baseURL: String, token: String, id: String, alarmed: Bool) async throws {
        let body = try JSONSerialization.data(withJSONObject: ["alarmed": alarmed])
        _ = try await send(baseURL: baseURL, token: token, method: "PATCH", path: "/api/devices/\(id)", body: body)
    }

    func setOverride(baseURL: String, token: String, id: String, alarmed: Bool, untilISO: String) async throws {
        let body = try JSONSerialization.data(withJSONObject: [
            "overrideAlarmed": alarmed,
            "overrideUntil": untilISO,
        ])
        _ = try await send(baseURL: baseURL, token: token, method: "PATCH", path: "/api/devices/\(id)", body: body)
    }

    func clearOverride(baseURL: String, token: String, id: String) async throws {
        let body = try JSONSerialization.data(withJSONObject: ["clearOverride": true])
        _ = try await send(baseURL: baseURL, token: token, method: "PATCH", path: "/api/devices/\(id)", body: body)
    }

    func saveSchedule(
        baseURL: String,
        token: String,
        id: String,
        rules: [ScheduleRule],
        timezoneOffsetMinutes: Int
    ) async throws {
        let rulesDicts: [[String: Any]] = rules.map {
            ["day": $0.day, "start": $0.start, "end": $0.end]
        }
        let body = try JSONSerialization.data(withJSONObject: [
            "scheduleRules": rulesDicts,
            "timezoneOffsetMinutes": timezoneOffsetMinutes,
        ])
        _ = try await send(baseURL: baseURL, token: token, method: "PATCH", path: "/api/devices/\(id)", body: body)
    }

    func deleteDevice(baseURL: String, token: String, id: String) async throws {
        _ = try await send(baseURL: baseURL, token: token, method: "DELETE", path: "/api/devices/\(id)")
    }

    func rotateWifiCode(baseURL: String, token: String, id: String) async throws -> RotateWifiCodeResponse {
        let data = try await send(
            baseURL: baseURL,
            token: token,
            method: "POST",
            path: "/api/devices/\(id)/wifi-code/rotate"
        )
        return try JSONDecoder().decode(RotateWifiCodeResponse.self, from: data)
    }

    func addShare(baseURL: String, token: String, deviceId: String, email: String, role: String) async throws {
        let body = try JSONSerialization.data(withJSONObject: [
            "email": email.trimmingCharacters(in: .whitespacesAndNewlines),
            "role": role,
        ])
        _ = try await send(baseURL: baseURL, token: token, method: "POST", path: "/api/devices/\(deviceId)/shares", body: body)
    }

    func updateShareRole(baseURL: String, token: String, deviceId: String, userId: String, role: String) async throws {
        let body = try JSONSerialization.data(withJSONObject: ["role": role])
        _ = try await send(
            baseURL: baseURL,
            token: token,
            method: "PATCH",
            path: "/api/devices/\(deviceId)/shares/\(userId)",
            body: body
        )
    }

    func removeShare(baseURL: String, token: String, deviceId: String, userId: String) async throws {
        _ = try await send(
            baseURL: baseURL,
            token: token,
            method: "DELETE",
            path: "/api/devices/\(deviceId)/shares/\(userId)"
        )
    }

    func leaveDevice(baseURL: String, token: String, deviceId: String) async throws {
        _ = try await send(baseURL: baseURL, token: token, method: "POST", path: "/api/devices/\(deviceId)/leave")
    }

    func registerMobileToken(baseURL: String, token: String, apnsToken: String, sandbox: Bool) async throws {
        let body = try JSONSerialization.data(withJSONObject: [
            "platform": "ios",
            "token": apnsToken,
            "sandbox": sandbox,
        ])
        _ = try await send(baseURL: baseURL, token: token, method: "POST", path: "/api/push/mobile", body: body)
    }

    func sendTestPush(baseURL: String, token: String) async throws -> TestPushResponse {
        let data = try await send(baseURL: baseURL, token: token, method: "POST", path: "/api/push/test")
        return try JSONDecoder().decode(TestPushResponse.self, from: data)
    }
}
