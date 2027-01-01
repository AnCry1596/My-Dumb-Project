import SwiftUI

struct SettingsView: View {
    @EnvironmentObject private var store: SessionStore
    @EnvironmentObject private var push: PushManager

    @State private var serverInput = ""
    @State private var feedback: String?
    @State private var testing = false

    private let api = SmartDoorAPI()

    var body: some View {
        NavigationStack {
            Form {
                if let user = store.user {
                    Section("Account") {
                        if let name = user.name, !name.isEmpty {
                            LabeledContent("Name", value: name)
                        }
                        LabeledContent("Email", value: user.email)
                    }
                }

                Section {
                    LabeledContent("Live WebSocket", value: push.liveStatus.rawValue)
                    LabeledContent("Notifications", value: push.permissionGranted ? "Allowed" : "Not allowed")
                    if let apns = push.apnsDeviceToken {
                        LabeledContent("APNs Token", value: "\(apns.prefix(12))...")
                    } else if push.apnsError != nil {
                        LabeledContent("APNs", value: "Unavailable (using live WS)")
                    }

                    Button("Enable / Request Notification Permission") {
                        push.requestPermissionAndRegister()
                    }

                    Button(testing ? "Sending test..." : "Send test notification") {
                        Task { await sendTest() }
                    }
                    .disabled(testing)

                    if let feedback {
                        Text(feedback)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                } header: {
                    Text("Push Notifications")
                } footer: {
                    Text("Live alerts arrive over WebSocket while active, with Background App Refresh check. Add SmartDoor to Home Screen in Safari or enable APNs with a paid Apple Developer account for killed-app background push.")
                }

                Section("Server") {
                    TextField("Server URL", text: $serverInput)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    Button("Save & Reconnect") {
                        store.serverURL = SessionStore.normalizeURL(serverInput)
                        if let token = store.token {
                            push.connect(serverURL: store.normalizedServerURL, token: token)
                        }
                        feedback = "Saved \(store.normalizedServerURL)"
                    }
                }

                Section {
                    Button("Sign out", role: .destructive) {
                        push.disconnect()
                        store.clearSession()
                    }
                }
            }
            .navigationTitle("Settings")
            .onAppear {
                serverInput = store.normalizedServerURL
                push.refreshPermissionStatus()
            }
        }
    }

    private func sendTest() async {
        guard let token = store.token else { return }
        testing = true
        feedback = nil
        defer { testing = false }
        do {
            let res = try await api.sendTestPush(baseURL: store.normalizedServerURL, token: token)
            feedback = "Test sent (\(res.wsDelivered) live socket\(res.wsDelivered == 1 ? "" : "s"))."
        } catch {
            feedback = "Test failed: \(error.localizedDescription)"
        }
    }
}
