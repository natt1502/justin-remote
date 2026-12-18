import UIKit

enum Haptics {
    static var enabled: Bool {
        get {
            if UserDefaults.standard.object(forKey: "jr_haptic") == nil { return true }
            return UserDefaults.standard.bool(forKey: "jr_haptic")
        }
        set { UserDefaults.standard.set(newValue, forKey: "jr_haptic") }
    }

    static func tap(strong: Bool = false) {
        guard enabled else { return }
        let gen = UIImpactFeedbackGenerator(style: strong ? .medium : .light)
        gen.prepare()
        gen.impactOccurred()
    }

    static func success() {
        guard enabled else { return }
        let gen = UINotificationFeedbackGenerator()
        gen.prepare()
        gen.notificationOccurred(.success)
    }
}
