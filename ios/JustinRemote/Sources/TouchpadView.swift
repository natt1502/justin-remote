import SwiftUI

struct TouchpadView: View {
    let sensitivity: String
    let onKey: (String, String) -> Void

    @State private var lastStepPos: CGPoint?
    @State private var didSwipe = false
    @State private var isHoldingOk = false
    @State private var ripplePos: CGPoint?
    @State private var holdWork: DispatchWorkItem?

    private var threshold: CGFloat {
        switch sensitivity {
        case "slow": return 38
        case "fast": return 18
        default: return 26
        }
    }

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 26, style: .continuous)
                .fill(.ultraThinMaterial)
                .overlay(
                    RoundedRectangle(cornerRadius: 26, style: .continuous)
                        .fill(
                            RadialGradient(
                                colors: [Color.white.opacity(0.05), Color.black.opacity(0.55)],
                                center: .center,
                                startRadius: 10,
                                endRadius: 260
                            )
                        )
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 26, style: .continuous)
                        .stroke(Color.white.opacity(0.12), lineWidth: 1)
                )

            VStack(spacing: 4) {
                Text("Vuốt để di chuyển · Chạm để OK")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(.white.opacity(0.74))
                Text("Giữ nhẹ để nhấn giữ OK · Vuốt nhanh để cuộn")
                    .font(.system(size: 11))
                    .foregroundStyle(.white.opacity(0.38))
            }
            .padding(.horizontal, 18)

            if let rp = ripplePos {
                Circle()
                    .fill(Color.white.opacity(0.2))
                    .frame(width: 64, height: 64)
                    .position(rp)
                    .transition(.scale.combined(with: .opacity))
            }
        }
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { val in
                    if lastStepPos == nil {
                        lastStepPos = val.location
                        didSwipe = false
                        let work = DispatchWorkItem {
                            if !didSwipe {
                                isHoldingOk = true
                                onKey("DPAD_CENTER", "down")
                            }
                        }
                        holdWork = work
                        DispatchQueue.main.asyncAfter(deadline: .now() + 0.42, execute: work)
                        return
                    }
                    guard let prev = lastStepPos else { return }
                    let dx = val.location.x - prev.x
                    let dy = val.location.y - prev.y
                    if abs(dx) >= threshold || abs(dy) >= threshold {
                        holdWork?.cancel()
                        didSwipe = true
                        if abs(dx) > abs(dy) {
                            onKey(dx > 0 ? "DPAD_RIGHT" : "DPAD_LEFT", "short")
                        } else {
                            onKey(dy > 0 ? "DPAD_DOWN" : "DPAD_UP", "short")
                        }
                        lastStepPos = val.location
                    }
                }
                .onEnded { val in
                    holdWork?.cancel()
                    if isHoldingOk {
                        isHoldingOk = false
                        onKey("DPAD_CENTER", "up")
                    } else if !didSwipe {
                        withAnimation(.easeOut(duration: 0.2)) { ripplePos = val.location }
                        onKey("DPAD_CENTER", "short")
                        DispatchQueue.main.asyncAfter(deadline: .now() + 0.22) {
                            withAnimation(.easeOut(duration: 0.15)) { ripplePos = nil }
                        }
                    }
                    lastStepPos = nil
                    didSwipe = false
                }
        )
    }
}
