import SwiftUI

struct DpadView: View {
    let onKey: (String, String) -> Void

    var body: some View {
        let gap: CGFloat = 8
        VStack(spacing: gap) {
            HStack(spacing: gap) {
                Color.clear
                HoldKeyButton(code: "DPAD_UP", systemImage: "chevron.up", isCenter: false, onKey: onKey)
                Color.clear
            }
            HStack(spacing: gap) {
                HoldKeyButton(code: "DPAD_LEFT", systemImage: "chevron.left", isCenter: false, onKey: onKey)
                HoldKeyButton(code: "DPAD_CENTER", title: "OK", isCenter: true, onKey: onKey)
                HoldKeyButton(code: "DPAD_RIGHT", systemImage: "chevron.right", isCenter: false, onKey: onKey)
            }
            HStack(spacing: gap) {
                Color.clear
                HoldKeyButton(code: "DPAD_DOWN", systemImage: "chevron.down", isCenter: false, onKey: onKey)
                Color.clear
            }
        }
        .frame(maxWidth: 268, maxHeight: 268)
        .aspectRatio(1, contentMode: .fit)
    }
}

private struct HoldKeyButton: View {
    let code: String
    var systemImage: String?
    var title: String?
    let isCenter: Bool
    let onKey: (String, String) -> Void

    @State private var pressed = false

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .fill(isCenter ? Color(red: 0.898, green: 0.035, blue: 0.078) : Color(red: 0.086, green: 0.086, blue: 0.102))
                .overlay(
                    RoundedRectangle(cornerRadius: 20, style: .continuous)
                        .stroke(Color.white.opacity(isCenter ? 0 : 0.09), lineWidth: 1)
                )
            if let img = systemImage {
                Image(systemName: img)
                    .font(.system(size: 20, weight: .bold))
                    .foregroundColor(.white)
            } else if let title {
                Text(title)
                    .font(.system(size: 16, weight: .bold))
                    .foregroundColor(.white)
            }
        }
        .scaleEffect(pressed ? 0.94 : 1.0)
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { _ in
                    if !pressed {
                        pressed = true
                        onKey(code, "down")
                    }
                }
                .onEnded { _ in
                    if pressed {
                        pressed = false
                        onKey(code, "up")
                    }
                }
        )
    }
}
