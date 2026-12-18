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

    @GestureState private var pressing = false

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .fill(isCenter ? Color(red: 0.898, green: 0.035, blue: 0.078) : Color.white.opacity(0.08))
                .overlay(
                    RoundedRectangle(cornerRadius: 20, style: .continuous)
                        .stroke(Color.white.opacity(isCenter ? 0.15 : 0.11), lineWidth: 1)
                )
            if let img = systemImage {
                Image(systemName: img)
                    .font(.system(size: 20, weight: .bold))
                    .foregroundStyle(.white)
            } else if let title {
                Text(title)
                    .font(.system(size: 16, weight: .bold))
                    .foregroundStyle(.white)
            }
        }
        .scaleEffect(pressing ? 0.94 : 1.0)
        .gesture(
            DragGesture(minimumDistance: 0)
                .updating($pressing) { _, state, _ in
                    if !state {
                        state = true
                        onKey(code, "down")
                    }
                }
                .onEnded { _ in
                    onKey(code, "up")
                }
        )
        .onChange(of: pressing) { isNowPressing in
            if !isNowPressing {
                onKey(code, "up")
            }
        }
    }
}

struct RepeatableKeyButton<Label: View>: View {
    let onTick: () -> Void
    @ViewBuilder let label: () -> Label

    @State private var timerTask: Task<Void, Never>?
    @GestureState private var pressing = false

    var body: some View {
        label()
            .scaleEffect(pressing ? 0.93 : 1.0)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .updating($pressing) { _, state, _ in
                        if !state {
                            state = true
                            onTick()
                            startRepeat()
                        }
                    }
                    .onEnded { _ in stopRepeat() }
            )
            .onChange(of: pressing) { now in
                if !now { stopRepeat() }
            }
    }

    private func startRepeat() {
        timerTask?.cancel()
        timerTask = Task {
            try? await Task.sleep(nanoseconds: 320_000_000)
            while !Task.isCancelled {
                onTick()
                try? await Task.sleep(nanoseconds: 110_000_000)
            }
        }
    }

    private func stopRepeat() {
        timerTask?.cancel()
        timerTask = nil
    }
}
