import Foundation
import SwiftUI

struct TvDevice: Codable, Identifiable, Equatable {
    let id: String
    let name: String
    let host: String
    let protocolType: String?
    let remote_port: UInt16
    let pair_port: UInt16
    let companion_port: UInt16
    let paired: Bool
    let mac_address: String?

    enum CodingKeys: String, CodingKey {
        case id, name, host, remote_port, pair_port, companion_port, paired, mac_address
        case protocolType = "protocol"
    }

    var brandLabel: String {
        switch protocolType {
        case "samsung_tizen": return "Samsung"
        case "lg_webos": return "LG webOS"
        default: return "Android TV"
        }
    }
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

enum PairStartMode {
    case failed
    case pin
    case tvPrompt
}

@MainActor
final class RemoteViewModel: ObservableObject {
    @Published var devices: [TvDevice] = []
    @Published var selectedId: String = UserDefaults.standard.string(forKey: "jr_ios_device") ?? ""
    @Published var remoteState = TvRemoteState()
    @Published var justinStatus = JustinPlayerStatus()
    @Published var toastMessage: String?
    @Published var pairingError: String?
    @Published var availableUpdate: RemoteUpdateInfo?
    @Published var checkingUpdate = false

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

        scanner = BonjourScanner { [weak self] id, name, host, port, proto in
            Task { @MainActor [weak self] in
                await self?.registerDiscovered(id: id, name: name, host: host, port: port, proto: proto)
            }
        }
        scanner?.start()
        Task {
            await triggerSsdpScan()
            await refreshDevices()
            connectWebSocket()
            await checkForUpdates(manual: false)
        }
    }

    func checkForUpdates(manual: Bool = false) async {
        if manual { checkingUpdate = true }
        defer { if manual { checkingUpdate = false } }
        let found = await AppUpdateChecker.checkLatest(force: manual)
        if let info = found {
            availableUpdate = info
        } else if manual {
            showToast("Bạn đang dùng bản mới nhất (v\(AppUpdateChecker.currentVersion))")
        }
    }

    func onBecomeActive() {
        scanner?.start()
        wsTask?.cancel(with: .goingAway, reason: nil)
        wsTask = nil
        connectWebSocket()
        Task {
            await triggerSsdpScan()
            await refreshDevices()
        }
    }

    func releaseAllHolds() {
        guard !selectedId.isEmpty else { return }
        sendWs(["type": "release_holds", "deviceId": selectedId])
    }

    private var baseURL: URL? {
        hubPort > 0 ? URL(string: "http://127.0.0.1:\(hubPort)") : nil
    }

    func selectDevice(_ id: String) {
        releaseAllHolds()
        if id != selectedId {
            remoteState = TvRemoteState(deviceId: id, connecting: true)
            justinStatus = JustinPlayerStatus()
        }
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

    func sendTextAndSubmit(_ value: String) {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !selectedId.isEmpty, !trimmed.isEmpty else { return }
        Haptics.tap(strong: true)
        sendWs(["type": "text", "deviceId": selectedId, "value": trimmed, "mode": "ime"])
        Task {
            try? await Task.sleep(nanoseconds: 140_000_000)
            sendKey("ENTER")
        }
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
        Task {
            await triggerSsdpScan()
            try? await Task.sleep(nanoseconds: 900_000_000)
            await refreshDevices()
        }
    }

    private func triggerSsdpScan() async {
        guard let url = baseURL?.appendingPathComponent("api/devices/scan") else { return }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        _ = try? await URLSession.shared.data(for: req)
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

    func registerDiscovered(id: String, name: String, host: String, port: UInt16, proto: String) async {
        guard let url = baseURL?.appendingPathComponent("api/devices/discovered") else { return }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let body: [String: Any] = [
            "id": id,
            "name": name,
            "host": host,
            "protocol": proto,
            "remote_port": Int(port),
        ]
        req.httpBody = try? JSONSerialization.data(withJSONObject: body)
        _ = try? await URLSession.shared.data(for: req)
        await refreshDevices()
    }

    func addManualDevice(name: String, host: String, proto: String, macAddress: String = "") async -> String? {
        guard let url = baseURL?.appendingPathComponent("api/devices/add") else { return "Lỗi máy chủ nội bộ" }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        var body: [String: Any] = ["name": name, "host": host, "protocol": proto]
        let macTrim = macAddress.trimmingCharacters(in: .whitespacesAndNewlines)
        if !macTrim.isEmpty {
            body["mac_address"] = macTrim
        }
        req.httpBody = try? JSONSerialization.data(withJSONObject: body)
        guard let (data, resp) = try? await URLSession.shared.data(for: req),
              let http = resp as? HTTPURLResponse else {
            return "Không thêm được thiết bị"
        }
        if http.statusCode != 200 {
            let err = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["error"] as? String
            return err ?? "Địa chỉ IP/MAC không hợp lệ"
        }
        await refreshDevices()
        return nil
    }

    func updateDevice(id: String, name: String? = nil, macAddress: String? = nil) async -> String? {
        guard let url = baseURL?.appendingPathComponent("api/devices/\(id)") else { return "Lỗi máy chủ nội bộ" }
        var req = URLRequest(url: url)
        req.httpMethod = "PATCH"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        var body: [String: Any] = [:]
        if let n = name { body["name"] = n }
        if let m = macAddress { body["mac_address"] = m }
        req.httpBody = try? JSONSerialization.data(withJSONObject: body)
        guard let (data, resp) = try? await URLSession.shared.data(for: req),
              let http = resp as? HTTPURLResponse else {
            return "Không lưu được thay đổi"
        }
        if http.statusCode != 200 {
            let err = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["error"] as? String
            return err ?? "Dữ liệu không hợp lệ"
        }
        await refreshDevices()
        return nil
    }

    func renameDevice(id: String, name: String) async {
        _ = await updateDevice(id: id, name: name)
    }

    func deleteDevice(id: String) async {
        guard let url = baseURL?.appendingPathComponent("api/devices/\(id)") else { return }
        var req = URLRequest(url: url)
        req.httpMethod = "DELETE"
        _ = try? await URLSession.shared.data(for: req)
        if selectedId == id { selectedId = "" }
        await refreshDevices()
    }

    func startPairing(deviceId: String) async -> PairStartMode {
        pairingError = nil
        guard let url = baseURL?.appendingPathComponent("api/devices/\(deviceId)/pair/start") else { return .failed }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        guard let (data, resp) = try? await URLSession.shared.data(for: req),
              let http = resp as? HTTPURLResponse else {
            pairingError = "Không kết nối được TV"
            return .failed
        }
        let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        if http.statusCode != 200 {
            pairingError = (obj?["error"] as? String) ?? "Không mở được ghép đôi"
            return .failed
        }
        if (obj?["mode"] as? String) == "tv_prompt" {
            selectedId = deviceId
            UserDefaults.standard.set(deviceId, forKey: "jr_ios_device")
            sendWs(["type": "select_device", "deviceId": deviceId])
            return .tvPrompt
        }
        return .pin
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
                    guard self.wsTask === task else { return }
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
