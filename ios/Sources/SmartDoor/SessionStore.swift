import Foundation
import Security

@MainActor
final class SessionStore: ObservableObject {
    static let defaultServerURL = "https://smartdoor.annnekkk.com"

    @Published var user: User?
    @Published var token: String?
    @Published var cachedWifiCodes: [CachedWifiCode] = []
    @Published var serverURL: String {
        didSet {
            let cleaned = Self.normalizeURL(serverURL)
            UserDefaults.standard.set(cleaned, forKey: Self.serverURLKey)
        }
    }
    @Published var checkingSession = false

    private static let serverURLKey = "smartdoor_server_url"
    private static let userDefaultsKey = "smartdoor_cached_user"
    private static let keychainService = "com.annnekkk.smartdoor"
    private static let keychainAccount = "session_jwt"
    private static let keychainWifiCodesAccount = "offline_wifi_codes"

    init() {
        let savedURL = UserDefaults.standard.string(forKey: Self.serverURLKey) ?? Self.defaultServerURL
        self.serverURL = Self.normalizeURL(savedURL)
        self.token = Self.readKeychainString(account: Self.keychainAccount)
        if let data = UserDefaults.standard.data(forKey: Self.userDefaultsKey),
           let cached = try? JSONDecoder().decode(User.self, from: data) {
            self.user = cached
        }
        if let raw = Self.readKeychainString(account: Self.keychainWifiCodesAccount),
           let data = raw.data(using: .utf8),
           let decoded = try? JSONDecoder().decode([CachedWifiCode].self, from: data) {
            self.cachedWifiCodes = decoded
        }
    }

    var isSignedIn: Bool {
        guard let t = token else { return false }
        return !t.isEmpty
    }

    var normalizedServerURL: String {
        Self.normalizeURL(serverURL)
    }

    func saveSession(user: User, token: String) {
        self.user = user
        self.token = token
        Self.saveKeychainString(token, account: Self.keychainAccount)
        if let data = try? JSONEncoder().encode(user) {
            UserDefaults.standard.set(data, forKey: Self.userDefaultsKey)
        }
    }

    func saveCachedWifiCodes(from devices: [Device]) {
        let entries: [CachedWifiCode] = devices.compactMap { dev in
            guard dev.isOwner, !dev.deviceId.isEmpty,
                  let code = dev.wifiConfigCode, !code.isEmpty else {
                return nil
            }
            return CachedWifiCode(
                id: dev.id,
                deviceId: dev.deviceId,
                name: dev.name,
                apSsid: dev.resolvedApSsid,
                wifiConfigCode: code
            )
        }
        self.cachedWifiCodes = entries
        if let data = try? JSONEncoder().encode(entries),
           let str = String(data: data, encoding: .utf8) {
            Self.saveKeychainString(str, account: Self.keychainWifiCodesAccount)
        }
    }

    func updateUser(_ user: User) {
        self.user = user
        if let data = try? JSONEncoder().encode(user) {
            UserDefaults.standard.set(data, forKey: Self.userDefaultsKey)
        }
    }

    func clearSession() {
        self.user = nil
        self.token = nil
        self.cachedWifiCodes = []
        Self.deleteKeychainItem(account: Self.keychainAccount)
        Self.deleteKeychainItem(account: Self.keychainWifiCodesAccount)
        UserDefaults.standard.removeObject(forKey: Self.userDefaultsKey)
    }

    static func normalizeURL(_ raw: String) -> String {
        var s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        while s.hasSuffix("/") { s.removeLast() }
        return s.isEmpty ? defaultServerURL : s
    }

    // MARK: - Keychain helpers

    private static func saveKeychainString(_ value: String, account: String) {
        let data = Data(value.utf8)
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: keychainService,
            kSecAttrAccount as String: account,
        ]
        SecItemDelete(query as CFDictionary)
        var addQuery = query
        addQuery[kSecValueData as String] = data
        addQuery[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
        SecItemAdd(addQuery as CFDictionary, nil)
    }

    private static func readKeychainString(account: String) -> String? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: keychainService,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var result: AnyObject?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        guard status == errSecSuccess, let data = result as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    private static func deleteKeychainItem(account: String) {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: keychainService,
            kSecAttrAccount as String: account,
        ]
        SecItemDelete(query as CFDictionary)
    }
}
