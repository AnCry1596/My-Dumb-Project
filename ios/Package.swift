// swift-tools-version: 6.0

import PackageDescription

let package = Package(
    name: "SmartDoor",
    platforms: [
        .iOS(.v17),
    ],
    products: [
        // An xtool project contains one library product representing the main iOS app.
        .library(
            name: "SmartDoor",
            targets: ["SmartDoor"]
        ),
    ],
    targets: [
        .target(
            name: "SmartDoor"
        ),
    ]
)
