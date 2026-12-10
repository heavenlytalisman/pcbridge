#if canImport(UIKit)
import SwiftUI

@main
public struct PCBridgeApp: App {
    @StateObject private var vm = BridgeViewModel()
    @Environment(\.scenePhase) private var scenePhase

    public init() {}

    public var body: some Scene {
        WindowGroup {
            ContentView(vm: vm)
                .onAppear { vm.start() }
                .onChange(of: scenePhase) { _, phase in
                    if phase == .active {
                        vm.start()
                    }
                }
        }
    }
}
#endif
