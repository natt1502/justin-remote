import SwiftUI

@main
struct JustinRemoteApp: App {
    @StateObject private var vm = RemoteViewModel()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            ContentView(vm: vm)
                .preferredColorScheme(.dark)
                .onChange(of: scenePhase) { phase in
                    if phase == .active {
                        vm.onBecomeActive()
                    } else {
                        vm.releaseAllHolds()
                    }
                }
        }
    }
}
