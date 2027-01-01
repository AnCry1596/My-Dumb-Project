import SwiftUI

struct LogsView: View {
    @EnvironmentObject private var store: SessionStore

    @State private var logs: [DoorLog]?
    @State private var total = 0
    @State private var page = 1
    @State private var errorMessage: String?

    private let api = SmartDoorAPI()
    private let pageSize = 25

    private var totalPages: Int {
        max(1, Int(ceil(Double(total) / Double(pageSize))))
    }

    var body: some View {
        NavigationStack {
            List {
                if let errorMessage {
                    Text(errorMessage)
                        .foregroundStyle(.red)
                        .font(.footnote)
                }

                if let logs {
                    if logs.isEmpty {
                        Text("No events logged yet.")
                            .foregroundStyle(.secondary)
                    } else {
                        Section {
                            ForEach(logs) { log in
                                HStack(alignment: .center) {
                                    VStack(alignment: .leading, spacing: 4) {
                                        HStack(spacing: 6) {
                                            Text(log.eventLabel)
                                                .font(.subheadline.weight(.medium))
                                            if log.alarm {
                                                Text("ALARM")
                                                    .font(.caption2.weight(.bold))
                                                    .foregroundStyle(.red)
                                            }
                                        }
                                        HStack(spacing: 6) {
                                            Text(log.deviceName)
                                                .font(.caption)
                                                .foregroundStyle(.secondary)
                                            if log.deviceRole != "owner" {
                                                Text("Shared")
                                                    .font(.caption2.weight(.medium))
                                                    .padding(.horizontal, 6)
                                                    .padding(.vertical, 1)
                                                    .background(Color.secondary.opacity(0.15))
                                                    .clipShape(Capsule())
                                            }
                                        }
                                    }
                                    Spacer()
                                    Text(DateFormatting.shortLocal(log.time))
                                        .font(.caption2)
                                        .foregroundStyle(.secondary)
                                }
                                .listRowBackground(log.alarm ? Color.red.opacity(0.12) : nil)
                            }
                        } header: {
                            Text(page == 1 ? "Live events (5s refresh)" : "Page \(page) of \(totalPages)")
                        }

                        if total > pageSize {
                            Section {
                                HStack {
                                    Button("Previous") { page = max(1, page - 1) }
                                        .disabled(page <= 1)
                                    Spacer()
                                    Text("Page \(page) of \(totalPages)")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                    Spacer()
                                    Button("Next") { page = min(totalPages, page + 1) }
                                        .disabled(page >= totalPages)
                                }
                            }
                        }
                    }
                } else if errorMessage == nil {
                    ProgressView("Loading logs...")
                }
            }
            .navigationTitle("SmartDoor Logs")
            .refreshable { await load() }
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        Task { await load() }
                    } label: {
                        Image(systemName: "arrow.clockwise")
                    }
                }
            }
            .task(id: page) {
                await load()
                if page == 1 {
                    while !Task.isCancelled {
                        try? await Task.sleep(nanoseconds: 5_000_000_000)
                        if Task.isCancelled { break }
                        await load()
                    }
                }
            }
        }
    }

    private func load() async {
        guard let token = store.token else { return }
        do {
            let res = try await api.listLogs(
                baseURL: store.normalizedServerURL,
                token: token,
                page: page,
                pageSize: pageSize
            )
            logs = res.logs
            total = res.total
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
