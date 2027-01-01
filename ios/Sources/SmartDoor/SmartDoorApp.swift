import BackgroundTasks
import SwiftUI
import UIKit
import UserNotifications

final class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate, @unchecked Sendable {
    static let refreshTaskID = "com.annnekkk.smartdoor.refresh"

    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        registerBackgroundRefresh()
        return true
    }

    func application(
        _ application: UIApplication,
        didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data
    ) {
        let hex = deviceToken.map { String(format: "%02x", $0) }.joined()
        Task { @MainActor in
            PushManager.shared.handleAPNsToken(hex)
        }
    }

    func application(
        _ application: UIApplication,
        didFailToRegisterForRemoteNotificationsWithError error: Error
    ) {
        let desc = error.localizedDescription
        Task { @MainActor in
            PushManager.shared.handleAPNsFailure(desc)
        }
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        return [.banner, .sound, .badge]
    }

    private func registerBackgroundRefresh() {
        BGTaskScheduler.shared.register(forTaskWithIdentifier: Self.refreshTaskID, using: nil) { task in
            guard let refreshTask = task as? BGAppRefreshTask else {
                task.setTaskCompleted(success: false)
                return
            }
            Self.scheduleNextRefresh()
            let runner = Task { @MainActor in
                let store = SessionStore()
                if let token = store.token, !token.isEmpty {
                    await PushManager.shared.checkMissedAlarmsInBackground(
                        serverURL: store.normalizedServerURL,
                        token: token
                    )
                }
                refreshTask.setTaskCompleted(success: true)
            }
            refreshTask.expirationHandler = {
                runner.cancel()
            }
        }
    }

    static func scheduleNextRefresh() {
        let request = BGAppRefreshTaskRequest(identifier: refreshTaskID)
        request.earliestBeginDate = Date(timeIntervalSinceNow: 15 * 60)
        try? BGTaskScheduler.shared.submit(request)
    }
}

@main
struct SmartDoorApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) var appDelegate
    @StateObject private var store = SessionStore()
    @StateObject private var push = PushManager.shared
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environmentObject(store)
                .environmentObject(push)
                .onChange(of: scenePhase) { _, phase in
                    if phase == .background {
                        AppDelegate.scheduleNextRefresh()
                    } else if phase == .active, let token = store.token, !token.isEmpty {
                        push.refreshPermissionStatus()
                        push.connect(serverURL: store.normalizedServerURL, token: token)
                    }
                }
        }
    }
}
