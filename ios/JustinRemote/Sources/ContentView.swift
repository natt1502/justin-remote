import SwiftUI

struct ContentView: View {
    @ObservedObject var vm: RemoteViewModel
    @AppStorage("jr_ios_mode") private var mode = "touch"
    @AppStorage("jr_ios_justin_force") private var forceJustin = false
    @State private var hapticOn = Haptics.enabled
    @State private var showKeyboard = false
    @State private var showPair = false
    @State private var showPrefs = false

    private let surface = Color(red: 0.086, green: 0.086, blue: 0.102)
    private let bg = Color(red: 0.035, green: 0.035, blue: 0.043)

    var body: some View {
        ZStack(alignment: .bottom) {
            bg.ignoresSafeArea()

            VStack(spacing: 10) {
                topBar
                statusBar

                Group {
                    if mode == "touch" {
                        TouchpadView { code, dir in vm.sendKey(code, dir: dir) }
                    } else {
                        DpadView { code, dir in vm.sendKey(code, dir: dir) }
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
                .frame(maxHeight: .infinity)

                navGrid
                volumeRow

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
                    .foregroundColor(.white)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(Capsule().fill(Color(white: 0.16)))
                    .padding(.bottom, 74)
            }
        }
        .sheet(isPresented: $showKeyboard) { KeyboardSheet(vm: vm, isPresented: $showKeyboard) }
        .sheet(isPresented: $showPair) { PairDeviceSheet(vm: vm, isPresented: $showPair) }
        .sheet(isPresented: $showPrefs) { prefsSheet }
    }

    private var topBar: some View {
        HStack(spacing: 8) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(vm.devices) { d in
                        Button {
                            vm.selectDevice(d.id)
                        } label: {
                            Text(d.name + (d.paired ? "" : " (Chưa ghép)"))
                                .font(.system(size: 13, weight: .semibold))
                                .padding(.horizontal, 12)
                                .padding(.vertical, 7)
                                .background(Capsule().fill(d.id == vm.selectedId ? Color.white : surface))
                                .foregroundColor(d.id == vm.selectedId ? .black : .gray)
                        }
                    }
                }
            }
            Button { showPair = true } label: { iconCircle("plus") }
            Button { showPrefs = true } label: { iconCircle("gearshape") }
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
                    .foregroundColor(.gray)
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
        .background(Capsule().fill(mode == tag ? Color(white: 0.16) : .clear))
        .foregroundColor(mode == tag ? .white : .gray)
    }

    private var navGrid: some View {
        HStack(spacing: 8) {
            navButton("arrow.uturn.backward", "Quay lại") { vm.sendKey("BACK") }
            navButton("house", "Trang chủ") { vm.sendKey("HOME") }
            navButton("keyboard", "Bàn phím") { showKeyboard = true }
            navButton("power", "Nguồn", tint: Color(red: 0.97, green: 0.44, blue: 0.44)) { vm.sendKey("POWER") }
        }
    }

    private func navButton(_ icon: String, _ label: String, tint: Color = .white, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(spacing: 3) {
                Image(systemName: icon).font(.system(size: 17, weight: .medium)).foregroundColor(tint)
                Text(label).font(.system(size: 10)).foregroundColor(.gray)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 9)
            .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(surface))
        }
    }

    private var volumeRow: some View {
        HStack {
            HStack(spacing: 0) {
                Button("−") { vm.sendKey("VOLUME_DOWN") }.frame(width: 46, height: 38)
                Divider().frame(height: 22)
                Button { vm.sendKey("VOLUME_MUTE") } label: {
                    Image(systemName: "speaker.slash").font(.system(size: 14))
                }.frame(width: 46, height: 38)
                Divider().frame(height: 22)
                Button("+") { vm.sendKey("VOLUME_UP") }.frame(width: 46, height: 38)
            }
            .foregroundColor(.white)
            .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(surface))

            Spacer()
            Text(volumeLabel).font(.system(size: 12)).foregroundColor(.gray)
            Button("HDMI") { vm.sendKey("TV_INPUT") }.buttonStyle(MiniPillStyle(surface: surface))
            Button("Menu") { vm.sendKey("MENU") }.buttonStyle(MiniPillStyle(surface: surface))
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
                    .foregroundColor(.white)
                Text(vm.justinStatus.title.isEmpty ? "Justin TV" : vm.justinStatus.title)
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundColor(.white)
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
            .foregroundColor(active ? .black : .white)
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
            .foregroundColor(accent ? Color(red: 0.99, green: 0.65, blue: 0.65) : .white)
    }

    private func iconCircle(_ name: String) -> some View {
        Image(systemName: name)
            .font(.system(size: 15, weight: .semibold))
            .foregroundColor(.white)
            .frame(width: 34, height: 34)
            .background(Circle().fill(surface))
    }

    private var prefsSheet: some View {
        NavigationView {
            Form {
                Toggle("Rung Taptic Engine", isOn: $hapticOn)
                    .onChange(of: hapticOn) { v in Haptics.enabled = v }
                Toggle("Luôn hiện thanh Justin TV", isOn: $forceJustin)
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
            .foregroundColor(.white)
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(RoundedRectangle(cornerRadius: 11).fill(surface))
            .scaleEffect(configuration.isPressed ? 0.95 : 1.0)
    }
}
