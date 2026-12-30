import SwiftUI

struct KeyboardSheet: View {
    @ObservedObject var vm: RemoteViewModel
    @Binding var isPresented: Bool
    @State private var text = ""
    @FocusState private var fieldFocused: Bool

    var body: some View {
        NavigationView {
            VStack(spacing: 14) {
                TextField("Nhập tên phim hoặc chữ tiếng Việt...", text: $text)
                    .textFieldStyle(.roundedBorder)
                    .focused($fieldFocused)
                    .submitLabel(.search)
                    .onSubmit {
                        vm.sendTextAndSubmit(text)
                        text = ""
                    }

                Text(
                    vm.remoteState.imeActive
                        ? "Ô nhập TV đang mở · Hỗ trợ tiếng Việt có dấu"
                        : "App dùng bàn phím riêng (Stremio/TV) · Tự động gõ từng phím"
                )
                .font(.caption)
                .foregroundStyle(vm.remoteState.imeActive ? Color.green : Color.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)

                HStack(spacing: 8) {
                    RepeatableKeyButton(onTick: { vm.sendKey("DEL") }) {
                        Label("Xóa", systemImage: "delete.left")
                            .font(.system(size: 14, weight: .semibold))
                            .padding(.horizontal, 12)
                            .padding(.vertical, 9)
                            .background(RoundedRectangle(cornerRadius: 10).fill(Color.white.opacity(0.1)))
                            .foregroundStyle(.white)
                    }

                    Button("Gửi chữ") {
                        vm.sendText(text, mode: "auto")
                        text = ""
                    }
                    .buttonStyle(.borderedProminent)

                    Button("Gõ phím") {
                        vm.sendText(text, mode: "keys")
                        text = ""
                    }
                    .buttonStyle(.bordered)

                    Button("Gửi & Tìm") {
                        vm.sendTextAndSubmit(text)
                        text = ""
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(.green)
                }

                HStack(spacing: 10) {
                    Button("Tìm Justin TV") {
                        vm.sendText(text, mode: "justin_search")
                        text = ""
                        isPresented = false
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(.red)

                    Button("↵ Enter") { vm.sendKey("ENTER") }
                        .buttonStyle(.bordered)
                }
                Spacer()
            }
            .padding()
            .onAppear {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) {
                    fieldFocused = true
                }
            }
            .navigationTitle("Gõ tiếng Việt lên TV")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Đóng") { isPresented = false }
                }
            }
        }
    }
}

struct PairDeviceSheet: View {
    @ObservedObject var vm: RemoteViewModel
    @Binding var isPresented: Bool

    @State private var pairingDev: TvDevice?
    @State private var awaitingTvPrompt: TvDevice?
    @State private var pin = ""
    @State private var manualName = ""
    @State private var manualHost = ""
    @State private var manualMac = ""
    @State private var manualProto = "android_tv"
    @State private var renameTarget: TvDevice?
    @State private var renameText = ""
    @State private var editMacText = ""

    var body: some View {
        NavigationView {
            List {
                Section("TV tìm thấy trong Wi-Fi") {
                    if vm.devices.isEmpty {
                        Text("Chưa thấy TV nào. Đảm bảo iPhone và TV cùng mạng Wi-Fi, hoặc nhập IP bên dưới.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    ForEach(vm.devices) { dev in
                        HStack {
                            VStack(alignment: .leading, spacing: 3) {
                                HStack(spacing: 6) {
                                    Text(dev.name).font(.headline)
                                    Text(dev.brandLabel)
                                        .font(.caption2.bold())
                                        .padding(.horizontal, 6).padding(.vertical, 2)
                                        .background(Capsule().fill(Color.white.opacity(0.12)))
                                }
                                Text("\(dev.host) · \(dev.paired ? "Đã ghép đôi" : "Chưa ghép")")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                Text(dev.mac_address.map { "MAC: \($0)" } ?? "Chưa có MAC (WoL)")
                                    .font(.caption2)
                                    .foregroundStyle(dev.mac_address == nil ? Color.orange.opacity(0.85) : Color.secondary)
                            }
                            Spacer()
                            Button {
                                renameTarget = dev
                                renameText = dev.name
                                editMacText = dev.mac_address ?? ""
                            } label: {
                                Image(systemName: "pencil")
                            }
                            .buttonStyle(.borderless)

                            Button(dev.paired ? "Ghép lại" : "Ghép đôi") {
                                Task {
                                    awaitingTvPrompt = nil
                                    pairingDev = nil
                                    switch await vm.startPairing(deviceId: dev.id) {
                                    case .pin:
                                        pairingDev = dev
                                        pin = ""
                                    case .tvPrompt:
                                        awaitingTvPrompt = dev
                                    case .failed:
                                        break
                                    }
                                }
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(dev.paired ? .gray : .red)
                        }
                    }
                    .onDelete { idxs in
                        for idx in idxs {
                            let id = vm.devices[idx].id
                            Task { await vm.deleteDevice(id: id) }
                        }
                    }
                }

                if let tv = awaitingTvPrompt {
                    Section("Xác nhận trên TV \(tv.name)") {
                        Text("Hãy nhìn lên màn hình \(tv.name) và bấm nút \"Cho phép (Allow)\", sau đó đóng cửa sổ này để điều khiển ngay.")
                            .font(.subheadline)
                            .foregroundStyle(.green)
                    }
                }

                if let dev = pairingDev {
                    Section("Nhập mã PIN 6 ký tự trên \(dev.name)") {
                        TextField("VD: A1B2C3", text: $pin)
                            .textInputAutocapitalization(.characters)
                            .autocorrectionDisabled()
                        if let err = vm.pairingError {
                            Text(err).font(.caption).foregroundStyle(.red)
                        }
                        Button("Xác nhận ghép đôi") {
                            Task {
                                if await vm.finishPairing(deviceId: dev.id, pin: pin) {
                                    pairingDev = nil
                                    isPresented = false
                                }
                            }
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(.red)
                    }
                } else if let err = vm.pairingError {
                    Section { Text(err).foregroundStyle(.red).font(.caption) }
                }

                Section("Thêm tay bằng IP") {
                    Picker("Hãng TV", selection: $manualProto) {
                        Text("Android TV / Google TV").tag("android_tv")
                        Text("Samsung Tizen").tag("samsung_tizen")
                        Text("LG webOS").tag("lg_webos")
                    }
                    TextField("Tên TV (VD: TV Phòng Khách)", text: $manualName)
                    TextField("Địa chỉ IP (VD: 192.168.1.50)", text: $manualHost)
                        .keyboardType(.numbersAndPunctuation)
                        .autocorrectionDisabled()
                    TextField("Địa chỉ MAC (tùy chọn, để bật nguồn)", text: $manualMac)
                        .textInputAutocapitalization(.characters)
                        .autocorrectionDisabled()
                    Button("Thêm thiết bị") {
                        let h = manualHost.trimmingCharacters(in: .whitespacesAndNewlines)
                        guard !h.isEmpty else { return }
                        let n = manualName.trimmingCharacters(in: .whitespacesAndNewlines)
                        let m = manualMac.trimmingCharacters(in: .whitespacesAndNewlines)
                        Task {
                            if let err = await vm.addManualDevice(name: n, host: h, proto: manualProto, macAddress: m) {
                                vm.showToast(err)
                            } else {
                                manualName = ""
                                manualHost = ""
                                manualMac = ""
                                vm.showToast("Đã thêm thiết bị")
                            }
                        }
                    }
                }
            }
            .alert("Sửa TV & MAC bật nguồn", isPresented: Binding(get: { renameTarget != nil }, set: { if !$0 { renameTarget = nil } })) {
                TextField("Tên TV", text: $renameText)
                TextField("Địa chỉ MAC (VD: AA:BB:CC:DD:EE:FF)", text: $editMacText)
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                Button("Lưu") {
                    if let target = renameTarget {
                        let newName = renameText
                        let newMac = editMacText
                        Task {
                            if let err = await vm.updateDevice(id: target.id, name: newName, macAddress: newMac) {
                                vm.showToast(err)
                            } else {
                                vm.showToast("Đã lưu thông tin TV")
                            }
                        }
                    }
                    renameTarget = nil
                }
                Button("Hủy", role: .cancel) { renameTarget = nil }
            }
            .navigationTitle("Thiết bị TV trong nhà")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .navigationBarLeading) {
                    Button("Quét lại") { vm.rescan() }
                }
                ToolbarItem(placement: .navigationBarTrailing) {
                    Button("Đóng") { isPresented = false }
                }
            }
        }
    }
}
