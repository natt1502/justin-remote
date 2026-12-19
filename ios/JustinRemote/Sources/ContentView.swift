import SwiftUI
import UIKit

struct ContentView: View {
    @Environment(\.openURL) private var openURL
    @ObservedObject var vm: RemoteViewModel
    @AppStorage("jr_ios_mode") private var mode = "touch"
    @AppStorage("jr_ios_justin_force") private var forceJustin = false
    @AppStorage("jr_touch_sens") private var touchSensitivity = "medium"
    @State private var hapticOn = Haptics.enabled
    @State private var showKeyboard = false
    @State private var showPair = false
    @State private var showPrefs = false
    @State private var suppressBackTap = false

    private let surface = Color.white.opacity(0.08)
    private let bg = Color(red: 0.035, green: 0.035, blue: 0.043)

    var body: some View {
        ZStack(alignment: .bottom) {
            bg.ignoresSafeArea()

            VStack(spacing: 10) {
                topBar
                statusBar

                Group {
                    if mode == "touch" {
                        TouchpadView(sensitivity: touchSensitivity) { code, dir in
                            vm.sendKey(code, dir: dir)
                        }
                    } else {
                        DpadView { code, dir in vm.sendKey(code, dir: dir) }
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
                .frame(maxHeight: .infinity)

                navGrid
                volumeRow
                mediaBar

                if vm.justinStatus.active || forceJustin {
                    justinBar
                }

                appDock
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 8)

            if let toast = vm.toastMessage {
                Text(toast)
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(Capsule().fill(.ultraThinMaterial))
                    .padding(.bottom, 74)
            }
        }
        .sheet(isPresented: $showKeyboard) { KeyboardSheet(vm: vm, isPresented: $showKeyboard) }
        .sheet(isPresented: $showPair) { PairDeviceSheet(vm: vm, isPresented: $showPair) }
        .sheet(isPresented: $showPrefs) { prefsSheet }
        .alert(
            vm.availableUpdate.map { "Có bản cập nhật mới v\($0.version)" } ?? "Cập nhật",
            isPresented: Binding(
                get: { vm.availableUpdate != nil },
                set: { if !$0 { vm.availableUpdate = nil } }
            ),
            presenting: vm.availableUpdate
        ) { upd in
            Button("Tải bản mới (.ipa)") {
                openURL(upd.downloadURL)
                vm.availableUpdate = nil
            }
            Button("Xem ghi chú") {
                openURL(upd.releasePageURL)
                vm.availableUpdate = nil
            }
            Button("Để sau", role: .cancel) {
                AppUpdateChecker.markSkipped(upd.version)
                vm.availableUpdate = nil
            }
        } message: { upd in
            Text(updateMessage(for: upd))
        }
    }

    private func updateMessage(for upd: RemoteUpdateInfo) -> String {
        let sizePart = AppUpdateChecker.formattedSize(upd.sizeBytes)
        let header = sizePart.isEmpty ? "Phiên bản v\(upd.version) đã sẵn sàng." : "Phiên bản v\(upd.version) (\(sizePart)) đã sẵn sàng."
        if upd.notes.isEmpty {
            return header
        }
        let clipped = String(upd.notes.prefix(240))
        return "\(header)\n\n\(clipped)"
    }

    private var topBar: some View {
        HStack(spacing: 8) {
            if vm.devices.isEmpty {
                Button {
                    showPair = true
                } label: {
                    Label("Tìm & Ghép đôi TV ngay", systemImage: "tv.and.hifispeaker.fill")
                        .font(.system(size: 13, weight: .semibold))
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .background(Capsule().fill(Color.red.opacity(0.85)))
                        .foregroundStyle(.white)
                }
                Spacer()
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(vm.devices) { d in
                            Button {
                                vm.selectDevice(d.id)
                            } label: {
                                Text(d.name + (d.paired || d.protocolType != "android_tv" ? "" : " (Chưa ghép)"))
                                    .font(.system(size: 13, weight: .semibold))
                                    .padding(.horizontal, 12)
                                    .padding(.vertical, 7)
                                    .background(Capsule().fill(d.id == vm.selectedId ? Color.white : surface))
                                    .foregroundStyle(d.id == vm.selectedId ? .black : .gray)
                            }
                        }
                    }
                }
            }
            Button { showPair = true } label: { iconCircle("plus") }
            Button { showPrefs = true } label: {
                iconCircle("gearshape")
                    .overlay(alignment: .topTrailing) {
                        if vm.availableUpdate != nil {
                            Circle()
                                .fill(Color.red)
                                .frame(width: 9, height: 9)
                                .offset(x: 1, y: -1)
                        }
                    }
            }
        }
    }

    private var statusBar: some View {
        HStack {
            HStack(spacing: 6) {
                Circle()
                    .fill(vm.remoteState.connected ? .green : (vm.remoteState.connecting ? .orange : .red))
                    .frame(width: 8, height: 8)
                Text(statusText)
                    .font(.system(size: 12))
                    .foregroundStyle(.gray)
                    .lineLimit(1)
            }
            Spacer()
            HStack(spacing: 2) {
                modeBtn("Touchpad", tag: "touch")
                modeBtn("Phím bấm", tag: "dpad")
            }
            .padding(2)
            .background(Capsule().fill(surface))
        }
    }

    private var statusText: String {
        if vm.remoteState.connected {
            if let app = vm.remoteState.currentApp?.split(separator: ".").last {
                return "Đã nối · \(app)"
            }
            return "Đã kết nối mượt"
        }
        return vm.remoteState.lastError ?? "Đang kết nối TV..."
    }

    private func modeBtn(_ title: String, tag: String) -> some View {
        Button(title) {
            Haptics.tap()
            mode = tag
        }
        .font(.system(size: 12, weight: .semibold))
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(Capsule().fill(mode == tag ? Color.white.opacity(0.16) : .clear))
        .foregroundStyle(mode == tag ? .white : .gray)
    }

    private var navGrid: some View {
        HStack(spacing: 8) {
            Button {
                if suppressBackTap {
                    suppressBackTap = false
                    return
                }
                vm.sendKey("BACK")
            } label: {
                navTile("arrow.uturn.backward", "Quay lại", tint: .white)
            }
            .simultaneousGesture(
                LongPressGesture(minimumDuration: 0.55).onEnded { _ in
                    suppressBackTap = true
                    Haptics.tap(strong: true)
                    vm.sendKey("HOME")
                }
            )

            navButton("house", "Trang chủ") { vm.sendKey("HOME") }
            navButton("keyboard", "Bàn phím") { showKeyboard = true }
            navButton("power", "Nguồn", tint: Color(red: 0.97, green: 0.44, blue: 0.44)) { vm.sendKey("POWER") }
        }
    }

    private func navButton(_ icon: String, _ label: String, tint: Color = .white, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            navTile(icon, label, tint: tint)
        }
    }

    private func navTile(_ icon: String, _ label: String, tint: Color) -> some View {
        VStack(spacing: 3) {
            Image(systemName: icon).font(.system(size: 17, weight: .medium)).foregroundStyle(tint)
            Text(label).font(.system(size: 10)).foregroundStyle(.gray)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 9)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(surface)
                .overlay(RoundedRectangle(cornerRadius: 16).stroke(Color.white.opacity(0.08), lineWidth: 1))
        )
    }

    private var volumeRow: some View {
        HStack {
            HStack(spacing: 0) {
                RepeatableKeyButton(onTick: { vm.sendKey("VOLUME_DOWN") }) {
                    Text("−").font(.system(size: 18, weight: .semibold)).frame(width: 46, height: 38)
                }
                Divider().frame(height: 22)
                Button { vm.sendKey("VOLUME_MUTE") } label: {
                    Image(systemName: "speaker.slash").font(.system(size: 14))
                }.frame(width: 46, height: 38)
                Divider().frame(height: 22)
                RepeatableKeyButton(onTick: { vm.sendKey("VOLUME_UP") }) {
                    Text("+").font(.system(size: 18, weight: .semibold)).frame(width: 46, height: 38)
                }
            }
            .foregroundStyle(.white)
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(surface)
                    .overlay(RoundedRectangle(cornerRadius: 14).stroke(Color.white.opacity(0.08), lineWidth: 1))
            )

            Spacer()
            Text(volumeLabel).font(.system(size: 12)).foregroundStyle(.gray)
            Button("HDMI") { vm.sendKey("TV_INPUT") }.buttonStyle(MiniPillStyle(surface: surface))
            Button("Menu") { vm.sendKey("MENU") }.buttonStyle(MiniPillStyle(surface: surface))
        }
    }

    private var mediaBar: some View {
        HStack(spacing: 6) {
            mediaBtn("backward.fill", "Tua lùi") { vm.sendKey("MEDIA_REWIND") }
            mediaBtn("playpause.fill", "Phát / Dừng") { vm.sendKey("MEDIA_PLAY_PAUSE") }
            mediaBtn("forward.fill", "Tua tới") { vm.sendKey("MEDIA_FAST_FORWARD") }
        }
    }

    private func mediaBtn(_ icon: String, _ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 5) {
                Image(systemName: icon).font(.system(size: 11))
                Text(title).font(.system(size: 11, weight: .semibold))
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 7)
            .background(RoundedRectangle(cornerRadius: 12).fill(surface))
            .foregroundStyle(.white.opacity(0.85))
        }
    }

    private var volumeLabel: String {
        if vm.remoteState.volumeMuted == true { return "Tắt tiếng" }
        if let lvl = vm.remoteState.volumeLevel {
            return "Âm lượng \(lvl)/\(vm.remoteState.volumeMax ?? 100)"
        }
        return "Âm lượng"
    }

    private var justinBar: some View {
        VStack(spacing: 6) {
            HStack {
                Text("JUSTIN TV")
                    .font(.system(size: 10, weight: .heavy))
                    .padding(.horizontal, 6).padding(.vertical, 2)
                    .background(RoundedRectangle(cornerRadius: 5).fill(.red))
                    .foregroundStyle(.white)
                Text(vm.justinStatus.title.isEmpty ? "Justin TV" : vm.justinStatus.title)
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(.white)
                    .lineLimit(1)
                Spacer()
            }
            HStack(spacing: 5) {
                jBtn("−30s") { vm.sendJustinCmd("seek_delta", value: -30000) }
                jBtn("−10s") { vm.sendJustinCmd("seek_delta", value: -10000) }
                jBtn(vm.justinStatus.isPlaying ? "⏸" : "▶", red: true) { vm.sendJustinCmd("play_pause") }
                jBtn("+10s") { vm.sendJustinCmd("seek_delta", value: 10000) }
                jBtn("+30s") { vm.sendJustinCmd("seek_delta", value: 30000) }
            }
            HStack(spacing: 5) {
                jBtn(vm.justinStatus.activeSub ?? "Phụ đề") { vm.sendJustinCmd("cycle_subtitle") }
                jBtn("Dịch AI", active: vm.justinStatus.aiSubActive) { vm.sendJustinCmd("toggle_ai_sub") }
                jBtn("Thuyết minh", active: vm.justinStatus.dubEnabled) { vm.sendJustinCmd("toggle_dub") }
            }
        }
        .padding(9)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Color.red.opacity(0.14))
                .overlay(RoundedRectangle(cornerRadius: 16).stroke(Color.red.opacity(0.38), lineWidth: 1))
        )
    }

    private func jBtn(_ title: String, red: Bool = false, active: Bool = false, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.system(size: 11, weight: .semibold))
            .frame(maxWidth: .infinity)
            .padding(.vertical, 6)
            .background(RoundedRectangle(cornerRadius: 9).fill(red ? .red : (active ? .white : Color.white.opacity(0.08))))
            .foregroundStyle(active ? .black : .white)
    }

    private var appDock: some View {
        HStack(spacing: 6) {
            appBtn("Justin TV", accent: true) { vm.launchApp("market://launch?id=vn.justindo.tv") }
            appBtn("YouTube") { vm.launchApp("market://launch?id=com.google.android.youtube.tv") }
            appBtn("Netflix") { vm.launchApp("market://launch?id=com.netflix.ninja") }
            appBtn("FPT Play") { vm.launchApp("https://fptplay.vn") }
        }
    }

    private func appBtn(_ title: String, accent: Bool = false, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.system(size: 11, weight: .bold))
            .frame(maxWidth: .infinity)
            .padding(.vertical, 9)
            .background(
                RoundedRectangle(cornerRadius: 13, style: .continuous)
                    .fill(surface)
                    .overlay(RoundedRectangle(cornerRadius: 13).stroke(accent ? Color.red.opacity(0.5) : Color.white.opacity(0.08), lineWidth: 1))
            )
            .foregroundStyle(accent ? Color(red: 0.99, green: 0.65, blue: 0.65) : .white)
    }

    private func iconCircle(_ name: String) -> some View {
        Image(systemName: name)
            .font(.system(size: 15, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: 34, height: 34)
            .background(Circle().fill(surface))
    }

    private var prefsSheet: some View {
        NavigationView {
            Form {
                Section("Cảm giác điều khiển") {
                    Toggle("Rung Taptic Engine", isOn: $hapticOn)
                        .onChange(of: hapticOn) { v in Haptics.enabled = v }
                    Picker("Độ nhạy Touchpad", selection: $touchSensitivity) {
                        Text("Chậm (Chính xác)").tag("slow")
                        Text("Vừa (Mặc định)").tag("medium")
                        Text("Nhanh (Lướt lẹ)").tag("fast")
                    }
                    Toggle("Luôn hiện thanh Justin TV", isOn: $forceJustin)
                }
                Section("Thông tin") {
                    Text("Justin Remote v\(AppUpdateChecker.currentVersion) (Rust Core)")
                        .foregroundStyle(.secondary)
                    Button {
                        Task { await vm.checkForUpdates(manual: true) }
                    } label: {
                        HStack {
                            Text("Kiểm tra bản cập nhật")
                            Spacer()
                            if vm.checkingUpdate {
                                ProgressView()
                            }
                        }
                    }
                    .disabled(vm.checkingUpdate)
                    if let upd = vm.availableUpdate {
                        Button("Tải bản mới v\(upd.version) (.ipa)") {
                            openURL(upd.downloadURL)
                        }
                        .foregroundStyle(.red)
                    }
                    Button("Sao chép nguồn AltStore / SideStore") {
                        UIPasteboard.general.string = AppUpdateChecker.altSourceURL
                        vm.showToast("Đã sao chép link nguồn AltStore/SideStore")
                    }
                    Text("Hỗ trợ: Android TV / Google TV, Samsung Tizen, LG webOS")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .navigationTitle("Cài đặt Remote")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Đóng") { showPrefs = false } }
            }
        }
    }
}

private struct MiniPillStyle: ButtonStyle {
    let surface: Color
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(.white)
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(RoundedRectangle(cornerRadius: 11).fill(surface))
            .scaleEffect(configuration.isPressed ? 0.95 : 1.0)
    }
}
