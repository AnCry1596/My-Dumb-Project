import Foundation
import UIKit
import UserNotifications

enum LivePushStatus: String, Sendable {
    case disconnected = "Disconnected"
    case connecting = "Connecting..."
    case connected = "Connected"
    case reconnecting = "Reconnecting..."
    case unauthorized = "Session expired"
}

@MainActor
final class PushManager: ObservableObject {
    static let shared = PushManager()

    @Published var liveStatus: LivePushStatus = .disconnected
    @Published var permissionGranted = false
    @Published var apnsDeviceToken: String?
    @Published var apnsError: String?

    private let api = SmartDoorAPI()
    private var webSocketTask: URLSessionWebSocketTask?
    private var listenTask: Task<Void, Never>?
    private var pingTask: Task<Void, Never>?
    private var activeServerURL: String?
    private var activeToken: String?
    private var retrySeconds: UInt64 = 2
    private static let lastSeenLogKey = "smartdoor_last_seen_alarm_id"

    private init() {}

    func requestPermissionAndRegister() {
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .badge, .sound]) { granted, _ in
            Task { @MainActor in
                self.permissionGranted = granted
                if granted {
                    // Attempts APNs registration when built with aps-environment entitlement;
                    // fails harmlessly on free Apple IDs while live WS notifications still work.
                    UIApplication.shared.registerForRemoteNotifications()
                }
            }
        }
    }

    func refreshPermissionStatus() {
        UNUserNotificationCenter.current().getNotificationSettings { settings in
            let ok = settings.authorizationStatus == .authorized || settings.authorizationStatus == .provisional
            Task { @MainActor in
                self.permissionGranted = ok
            }
        }
    }

    func handleAPNsToken(_ tokenHex: String) {
        self.apnsDeviceToken = tokenHex
        self.apnsError = nil
        uploadAPNsTokenIfPossible()
    }

    func handleAPNsFailure(_ message: String) {
        self.apnsError = message
    }

    func connect(serverURL: String, token: String) {
        activeServerURL = serverURL
        activeToken = token
        retrySeconds = 2
        uploadAPNsTokenIfPossible()
        openSocket()
    }

    func disconnect() {
        activeServerURL = nil
        activeToken = nil
        listenTask?.cancel()
        listenTask = nil
        pingTask?.cancel()
        pingTask = nil
        webSocketTask?.cancel(with: .normalClosure, reason: nil)
        webSocketTask = nil
        liveStatus = .disconnected
    }

    private func uploadAPNsTokenIfPossible() {
        guard let apnsToken = apnsDeviceToken,
              let baseURL = activeServerURL,
              let jwt = activeToken else { return }
        #if DEBUG
        let sandbox = true
        #else
        let sandbox = false
        #endif
        Task {
            try? await api.registerMobileToken(baseURL: baseURL, token: jwt, apnsToken: apnsToken, sandbox: sandbox)
        }
    }

    private func openSocket() {
        listenTask?.cancel()
        pingTask?.cancel()
        webSocketTask?.cancel(with: .goingAway, reason: nil)
        webSocketTask = nil

        guard let baseURL = activeServerURL, let jwt = activeToken, !jwt.isEmpty else {
            liveStatus = .disconnected
            return
        }

        let wsBase = baseURL
            .replacingOccurrences(of: "https://", with: "wss://")
            .replacingOccurrences(of: "http://", with: "ws://")
        guard let url = URL(string: "\(wsBase)/ws/user") else {
            liveStatus = .disconnected
            return
        }

        var req = URLRequest(url: url)
        req.setValue("Bearer \(jwt)", forHTTPHeaderField: "Authorization")

        liveStatus = .connecting
        let task = URLSession.shared.webSocketTask(with: req)
        self.webSocketTask = task
        task.resume()

        listenTask = Task { [weak self] in
            guard let self else { return }
            while !Task.isCancelled {
                do {
                    let message = try await task.receive()
                    self.retrySeconds = 2
                    if self.liveStatus != .connected {
                        self.liveStatus = .connected
                    }
                    if case .string(let text) = message {
                        self.handleIncomingText(text)
                    }
                } catch {
                    if Task.isCancelled { return }
                    self.scheduleReconnect()
                    return
                }
            }
        }

        pingTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 20_000_000_000)
                guard let self, let ws = self.webSocketTask else { return }
                ws.sendPing { [weak self] err in
                    if err != nil {
                        Task { @MainActor in
                            self?.scheduleReconnect()
                        }
                    }
                }
            }
        }
    }

    private func handleIncomingText(_ text: String) {
        guard let data = text.data(using: .utf8),
              let msg = try? JSONDecoder().decode(WsIncomingMessage.self, from: data) else {
            return
        }
        switch msg.type {
        case "connected":
            liveStatus = .connected
        case "notification":
            postLocalNotification(
                id: msg.id ?? UUID().uuidString,
                title: msg.title ?? "SmartDoor Alert",
                body: msg.body ?? "",
                isAlarm: msg.kind == "alarm" || msg.kind == "security"
            )
        case "error":
            if msg.code == "unauthorized" {
                disconnect()
                liveStatus = .unauthorized
            }
        default:
            break
        }
    }

    private func scheduleReconnect() {
        guard activeServerURL != nil, activeToken != nil else {
            liveStatus = .disconnected
            return
        }
        liveStatus = .reconnecting
        let wait = retrySeconds
        retrySeconds = min(retrySeconds * 2, 30)
        listenTask?.cancel()
        pingTask?.cancel()
        listenTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: wait * 1_000_000_000)
            guard !Task.isCancelled, let self else { return }
            self.openSocket()
        }
    }

    func postLocalNotification(id: String, title: String, body: String, isAlarm: Bool) {
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = .default
        if isAlarm {
            content.interruptionLevel = .timeSensitive
        }
        let req = UNNotificationRequest(identifier: id, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(req)
    }

    /// Background App Refresh check: inspects latest alarm log when woken by iOS.
    func checkMissedAlarmsInBackground(serverURL: String, token: String) async {
        guard let res = try? await api.listLogs(baseURL: serverURL, token: token, page: 1, pageSize: 5),
              let latestAlarm = res.logs.first(where: { $0.alarm }) else {
            return
        }
        let prev = UserDefaults.standard.string(forKey: Self.lastSeenLogKey)
        if prev != latestAlarm.id {
            UserDefaults.standard.set(latestAlarm.id, forKey: Self.lastSeenLogKey)
            if prev != nil {
                postLocalNotification(
                    id: "bg-\(latestAlarm.id)",
                    title: "Alarm: \(latestAlarm.deviceName)",
                    body: "\(latestAlarm.eventLabel) at \(DateFormatting.shortLocal(latestAlarm.time))",
                    isAlarm: true
                )
            }
        }
    }
}
