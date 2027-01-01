import SwiftUI

struct AuthView: View {
    @EnvironmentObject private var store: SessionStore
    @EnvironmentObject private var push: PushManager

    @State private var isSignup = false
    @State private var name = ""
    @State private var email = ""
    @State private var password = ""
    @State private var serverURL = ""
    @State private var showServer = false
    @State private var busy = false
    @State private var errorMessage: String?

    private let api = SmartDoorAPI()

    var body: some View {
        NavigationStack {
            Form {
                Section(isSignup ? "Create account" : "Sign in") {
                    if isSignup {
                        TextField("Name (optional)", text: $name)
                            .textContentType(.name)
                    }
                    TextField("Email", text: $email)
                        .keyboardType(.emailAddress)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .textContentType(.emailAddress)
                    SecureField(isSignup ? "Password (min 8 chars)" : "Password", text: $password)
                        .textContentType(isSignup ? .newPassword : .password)
                }

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .foregroundStyle(.red)
                            .font(.footnote)
                    }
                }

                Section {
                    Button {
                        Task { await submit() }
                    } label: {
                        HStack {
                            Spacer()
                            if busy {
                                ProgressView()
                            } else {
                                Text(isSignup ? "Sign up" : "Sign in")
                                    .fontWeight(.semibold)
                            }
                            Spacer()
                        }
                    }
                    .disabled(busy || email.trimmingCharacters(in: .whitespaces).isEmpty || password.isEmpty)
                }

                Section {
                    Button(isSignup ? "Already have an account? Sign in" : "No account? Sign up") {
                        isSignup.toggle()
                        errorMessage = nil
                    }

                    DisclosureGroup("Server URL", isExpanded: $showServer) {
                        TextField("https://smartdoor.annnekkk.com", text: $serverURL)
                            .keyboardType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                    }
                }
            }
            .navigationTitle("SmartDoor")
            .onAppear {
                if serverURL.isEmpty {
                    serverURL = store.normalizedServerURL
                }
            }
        }
    }

    private func submit() async {
        busy = true
        errorMessage = nil
        defer { busy = false }

        let targetURL = SessionStore.normalizeURL(serverURL)
        store.serverURL = targetURL

        do {
            let resp: AuthResponse
            if isSignup {
                resp = try await api.signup(baseURL: targetURL, email: email, password: password, name: name)
            } else {
                resp = try await api.login(baseURL: targetURL, email: email, password: password)
            }
            store.saveSession(user: resp.user, token: resp.token)
            push.requestPermissionAndRegister()
            push.connect(serverURL: targetURL, token: resp.token)
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
