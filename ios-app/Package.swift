// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "PCBridge",
    platforms: [
        .iOS(.v17),
        .macOS(.v14)
    ],
    products: [
        .library(
            name: "PCBridge",
            targets: ["PCBridge"]
        ),
        .library(
            name: "PCBridgeCore",
            targets: ["PCBridgeCore"]
        )
    ],
    targets: [
        .target(
            name: "PCBridgeCore",
            dependencies: []
        ),
        .target(
            name: "PCBridge",
            dependencies: ["PCBridgeCore"],
            resources: [
                .copy("Resources/ascii")
            ]
        ),
        .testTarget(
            name: "PCBridgeCoreTests",
            dependencies: ["PCBridgeCore"]
        )
    ]
)
