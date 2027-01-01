import SwiftUI

struct ContentView: View {
    @EnvironmentObject private var store: SessionStore
    @EnvironmentObject private var push: PushManager

    private let api = SmartDoorAPI()

    var body: some View {
        Group {
            if store.checkingSession && store.user == nil {
                ProgressView("Checking session...")
            } else if store.user == nil || !store.isSignedIn {
                AuthView()
            } else {
                TabView {
                    LogsView()
                        .tabItem {
                            Label("Logs", systemImage: "clock.arrow.circlepath")
                        }

                    DevicesView()
                        .tabItem {
                            Label("Devices", systemImage: "door.left.hand.closed")
                        }

                    SettingsView()
                        .tabItem {
                            Label("Settings", systemImage: "gearshape")
                        }
                }
            }
        }
        .task {
            push.refreshPermissionStatus()
            guard let token = store.token, !token.isEmpty else { return }
            store.checkingSession = true
            defer { store.checkingSession = false }
            do {
                let user = try await api.me(baseURL: store.normalizedServerURL, token: token)
                store.updateUser(user)
                push.requestPermissionAndRegister()
                push.connect(serverURL: store.normalizedServerURL, token: token)
            } catch let err as APIError where err.statusCode == 401 {
                push.disconnect()
                store.clearSession()
            } catch {
                // Keep cached session while offline
                push.connect(serverURL: store.normalizedServerURL, token: token)
            }
        }
    }
}
