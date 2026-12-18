import SwiftUI

struct KeyboardSheet: View {
    @ObservedObject var vm: RemoteViewModel
    @Binding var isPresented: Bool
    @State private var text = ""

    var body: some View {
        NavigationView {
            VStack(spacing: 14) {
                TextField("Nhập tên phim hoặc chữ tiếng Việt...", text: $text)
                    .textFieldStyle(.roundedBorder)
                    .submitLabel(.send)
                    .onSubmit {
                        vm.sendText(text, mode: "ime")
                        text = ""
                    }

                HStack(spacing: 10) {
                    Button("⌫ Xóa") { vm.sendKey("DEL") }
                        .buttonStyle(.bordered)
                    Button("Gửi lên ô TV") {
                        vm.sendText(text, mode: "ime")
                        text = ""
                    }
                    .buttonStyle(.borderedProminent)
                    Button("Tìm Justin TV") {
                        vm.sendText(text, mode: "justin_search")
                        text = ""
                        isPresented = false
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(.red)
                }

                Button("↵ Enter") { vm.sendKey("ENTER") }
                    .buttonStyle(.bordered)
                Spacer()
            }
            .padding()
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
    @State private var pin = ""
    @State private var manualName = ""
    @State private var manualHost = ""

    var body: some View {
        NavigationView {
            List {
                Section("TV tìm thấy trong Wi-Fi") {
                    if vm.devices.isEmpty {
                        Text("Chưa thấy TV nào. Đảm bảo iPhone và TV cùng mạng Wi-Fi, hoặc nhập IP bên dưới.")
                            .font(.caption)
                            .foregroundColor(.secondary)
                    }
                    ForEach(vm.devices) { dev in
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(dev.name).font(.headline)
                                Text("\(dev.host) · \(dev.paired ? "Đã ghép đôi" : "Chưa ghép")")
                                    .font(.caption)
                                    .foregroundColor(.secondary)
                            }
                            Spacer()
                            Button(dev.paired ? "Ghép lại" : "Ghép đôi") {
                                Task {
                                    if await vm.startPairing(deviceId: dev.id) {
                                        pairingDev = dev
                                        pin = ""
                                    }
                                }
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(dev.paired ? .gray : .red)
                        }
                    }
                }

                if let dev = pairingDev {
                    Section("Nhập mã PIN 6 ký tự trên \(dev.name)") {
                        TextField("VD: A1B2C3", text: $pin)
                            .textInputAutocapitalization(.characters)
                            .autocorrectionDisabled()
                        if let err = vm.pairingError {
                            Text(err).font(.caption).foregroundColor(.red)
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
                    Section { Text(err).foregroundColor(.red).font(.caption) }
                }

                Section("Thêm tay bằng IP") {
                    TextField("Tên TV (VD: TV TCL)", text: $manualName)
                    TextField("Địa chỉ IP (VD: 192.168.1.42)", text: $manualHost)
                        .keyboardType(.decimalPad)
                    Button("Thêm thiết bị") {
                        let h = manualHost.trimmingCharacters(in: .whitespacesAndNewlines)
                        guard !h.isEmpty else { return }
                        let n = manualName.trimmingCharacters(in: .whitespacesAndNewlines)
                        Task {
                            await vm.addManualDevice(name: n.isEmpty ? h : n, host: h)
                            manualName = ""
                            manualHost = ""
                        }
                    }
                }
            }
            .navigationTitle("Thiết bị TV trong nhà")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .navigationBarLeading) {
                    Button("Quét lại") { vm.rescan() }
                }
                ToolbarItem(placement: .cancellationAction) {
                    Button("Đóng") { isPresented = false }
                }
            }
        }
    }
}
