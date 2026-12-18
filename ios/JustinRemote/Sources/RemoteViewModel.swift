import Foundation
import SwiftUI

struct TvDevice: Codable, Identifiable, Equatable {
    let id: String
    let name: String
    let host: String
    let remote_port: UInt16
    let pair_port: UInt16
    let companion_port: UInt16
    let paired: Bool
}

struct TvRemoteState: Codable {
    var deviceId: String = ""
    var connected: Bool = false
    var connecting: Bool = false
    var volumeLevel: Int?
    var volumeMax: Int?
    var volumeMuted: Bool?
    var currentApp: String?
    var lastError: String?
}

struct JustinPlayerStatus: Codable {
    var active: Bool = false
    var title: String = ""
    var isPlaying: Bool = false
    var activeSub: String?
    var aiSubActive: Bool = false
    var dubEnabled: Bool = false
}

@MainActor
final class RemoteViewModel: ObservableObject {
    @Published var devices: [TvDevice] = []
    @Published var selectedId: String = UserDefaults.standard.string(forKey: "jr_ios_device") ?? ""
    @Published var remoteState = TvRemoteState()
    @Published var justinStatus = JustinPlayerStatus()
    @Published var toastMessage: String?
    @Published var pairingError: String?

    private var hubPort: UInt16 = 0
    private var wsTask: URLSessionWebSocketTask?
    private var scanner: BonjourScanner?

    init() {
        startHubAndScan()
    }

    private func startHubAndScan() {
        let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)
            .first?.appendingPathComponent("justin-remote", isDirectory: true)
            ?? FileManager.default.temporaryDirectory
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        hubPort = dir.path.withCString { jr_start_ios_hub($0) }

        scanner = BonjourScanner { [weak self] id, name, host, port in
            Task { @MainActor [weak self] in
                await self?.registerDiscovered(id: id, name: name, host: host, port: port)
            }
        }
        scanner?.start()
        Task {
            await refreshDevices()
            connectWebSocket()
        }
    }

    func onBecomeActive() {
        scanner?.start()
        connectWebSocket()
        Task { await refreshDevices() }
    }

    private var baseURL: URL? {
        hubPort > 0 ? URL(string: "http://127.0.0.1:\(hubPort)") : nil
    }

    func selectDevice(_ id: String) {
        selectedId = id
        UserDefaults.standard.set(id, forKey: "jr_ios_device")
        sendWs(["type": "select_device", "deviceId": id])
    }

    func sendKey(_ code: String, dir: String = "short") {
        guard !selectedId.isEmpty else {
            showToast("Hãy bấm + để ghép đôi TV trước")
            return
        }
        Haptics.tap(strong: dir != "short")
        sendWs(["type": "key", "deviceId": selectedId, "code": code, "dir": dir])
    }

    func sendText(_ value: String, mode: String) {
        guard !selectedId.isEmpty, !value.isEmpty else { return }
        Haptics.tap()
        sendWs(["type": "text", "deviceId": selectedId, "value": value, "mode": mode])
    }

    func launchApp(_ link: String) {
        guard !selectedId.isEmpty else {
            showToast("Hãy chọn TV trước")
            return
        }
        Haptics.tap()
        sendWs(["type": "launch_app", "deviceId": selectedId, "link": link])
    }

    func sendJustinCmd(_ action: String, value: Int? = nil) {
        guard !selectedId.isEmpty else { return }
        Haptics.tap()
        var obj: [String: Any] = ["type": "justin_cmd", "deviceId": selectedId, "action": action]
        if let v = value { obj["value"] = v }
        sendWs(obj)
    }

    func rescan() {
        scanner?.start()
        showToast("Đang quét TV trong Wi-Fi...")
        Task { await refreshDevices() }
    }

    func refreshDevices() async {
        guard let url = baseURL?.appendingPathComponent("api/devices") else { return }
        guard let (data, _) = try? await URLSession.shared.data(from: url),
              let list = try? JSONDecoder().decode([TvDevice].self, from: data) else { return }
        devices = list
        if (selectedId.isEmpty || !list.contains(where: { $0.id == selectedId })), let first = list.first {
            selectedId = first.id
            UserDefaults.standard.set(selectedId, forKey: "jr_ios_device")
            sendWs(["type": "select_device", "deviceId": selectedId])
        }
    }

    func registerDiscovered(id: String, name: String, host: String, port: UInt16) async {
        guard let url = baseURL?.appendingPathComponent("api/devices/discovered") else { return }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let body: [String: Any] = ["id": id, "name": name, "host": host, "remote_port": Int(port)]
        req.httpBody = try? JSONSerialization.data(withJSONObject: body)
        _ = try? await URLSession.shared.data(for: req)
        await refreshDevices()
    }

    func addManualDevice(name: String, host: String) async {
        guard let url = baseURL?.appendingPathComponent("api/devices/add") else { return }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try? JSONSerialization.data(withJSONObject: ["name": name, "host": host])
        _ = try? await URLSession.shared.data(for: req)
        await refreshDevices()
    }

    func startPairing(deviceId: String) async -> Bool {
        pairingError = nil
        guard let url = baseURL?.appendingPathComponent("api/devices/\(deviceId)/pair/start") else { return false }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        guard let (data, resp) = try? await URLSession.shared.data(for: req),
              let http = resp as? HTTPURLResponse else {
            pairingError = "Không kết nối được TV"
            return false
        }
        if http.statusCode != 200 {
            let err = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["error"] as? String
            pairingError = err ?? "Không mở được ghép đôi (cổng 6467)"
            return false
        }
        return true
    }

    func finishPairing(deviceId: String, pin: String) async -> Bool {
        pairingError = nil
        guard let url = baseURL?.appendingPathComponent("api/devices/\(deviceId)/pair/finish") else { return false }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try? JSONSerialization.data(withJSONObject: ["pin": pin])
        guard let (data, resp) = try? await URLSession.shared.data(for: req),
              let http = resp as? HTTPURLResponse else {
            pairingError = "Lỗi gửi mã PIN"
            return false
        }
        if http.statusCode != 200 {
            let err = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["error"] as? String
            pairingError = err ?? "Mã PIN không đúng"
            return false
        }
        Haptics.success()
        selectedId = deviceId
        UserDefaults.standard.set(deviceId, forKey: "jr_ios_device")
        await refreshDevices()
        sendWs(["type": "select_device", "deviceId": deviceId])
        showToast("Ghép đôi thành công!")
        return true
    }

    private func connectWebSocket() {
        guard hubPort > 0 else { return }
        if wsTask?.state == .running { return }
        guard let url = URL(string: "ws://127.0.0.1:\(hubPort)/ws") else { return }
        let task = URLSession.shared.webSocketTask(with: url)
        wsTask = task
        task.resume()
        if !selectedId.isEmpty {
            sendWs(["type": "select_device", "deviceId": selectedId])
        }
        receiveLoop(task)
    }

    private func receiveLoop(_ task: URLSessionWebSocketTask) {
        task.receive { [weak self] result in
            Task { @MainActor [weak self] in
                guard let self else { return }
                switch result {
                case .success(.string(let text)):
                    self.handleWsText(text)
                    self.receiveLoop(task)
                case .success:
                    self.receiveLoop(task)
                case .failure:
                    self.wsTask = nil
                    try? await Task.sleep(nanoseconds: 400_000_000)
                    self.connectWebSocket()
                }
            }
        }
    }

    private func handleWsText(_ text: String) {
        guard let data = text.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let type = obj["type"] as? String else { return }
        if type == "state", let stObj = obj["state"],
           let stData = try? JSONSerialization.data(withJSONObject: stObj),
           let st = try? JSONDecoder().decode(TvRemoteState.self, from: stData),
           st.deviceId == selectedId {
            remoteState = st
        } else if type == "justin_state", let jObj = obj["status"],
                  let jData = try? JSONSerialization.data(withJSONObject: jObj),
                  let j = try? JSONDecoder().decode(JustinPlayerStatus.self, from: jData) {
            justinStatus = j
        } else if type == "toast", let msg = obj["message"] as? String {
            showToast(msg)
        }
    }

    private func sendWs(_ payload: [String: Any]) {
        guard let data = try? JSONSerialization.data(withJSONObject: payload),
              let str = String(data: data, encoding: .utf8) else { return }
        wsTask?.send(.string(str)) { _ in }
    }

    func showToast(_ msg: String) {
        toastMessage = msg
        Task {
            try? await Task.sleep(nanoseconds: 2_200_000_000)
            if toastMessage == msg { toastMessage = nil }
        }
    }
}
