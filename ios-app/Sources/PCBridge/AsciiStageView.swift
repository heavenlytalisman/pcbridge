#if canImport(UIKit)
import Foundation
import SwiftUI

public struct AsciiStageView: View {
    public let isConnected: Bool
    @State private var sceneIndex: Int = 0

    private static let sceneNames = ["Signal wave", "Torus", "Bridge pulse"]

    public init(isConnected: Bool) {
        self.isConnected = isConnected
    }

    public var body: some View {
        TimelineView(.periodic(from: .now, by: 1.0 / 12.0)) { context in
            let t = context.date.timeIntervalSinceReferenceDate
            let frame = AsciiRenderer.render(
                scene: sceneIndex,
                time: t,
                cols: 42,
                rows: 16,
                speed: isConnected ? 1.0 : 0.45
            )

            VStack(spacing: 0) {
                Text(frame)
                    .font(.system(size: 10, weight: .regular, design: .monospaced))
                    .foregroundStyle(isConnected ? Color.primary.opacity(0.62) : Color.primary.opacity(0.32))
                    .lineSpacing(1.5)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .padding(.horizontal, 8)
                    .padding(.top, 12)

                HStack {
                    Text(Self.sceneNames[sceneIndex])
                        .font(.system(size: 11, weight: .regular, design: .monospaced))
                        .foregroundStyle(Color.primary.opacity(0.38))
                    Spacer()
                    Text("Tap to switch")
                        .font(.system(size: 11, weight: .regular, design: .monospaced))
                        .foregroundStyle(Color.primary.opacity(0.28))
                }
                .padding(.horizontal, 14)
                .padding(.bottom, 12)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(Rectangle())
            .onTapGesture {
                sceneIndex = (sceneIndex + 1) % Self.sceneNames.count
            }
        }
        .accessibilityLabel("ASCII animation, tap to switch scene")
    }
}

enum AsciiRenderer {
    private static let ramp: [Character] = Array(" .:-=+*#%@")

    static func render(scene: Int, time: Double, cols: Int, rows: Int, speed: Double) -> String {
        switch scene {
        case 1:
            return renderTorus(time: time * speed, cols: cols, rows: rows)
        case 2:
            return renderBridgePulse(time: time * speed, cols: cols, rows: rows)
        default:
            return renderSignalWave(time: time * speed, cols: cols, rows: rows)
        }
    }

    private static func renderSignalWave(time: Double, cols: Int, rows: Int) -> String {
        let maxIdx = Double(ramp.count - 1)
        var lines: [String] = []
        lines.reserveCapacity(rows)

        for y in 0..<rows {
            var line = ""
            line.reserveCapacity(cols)
            let ny = (Double(y) / Double(rows - 1)) * 2.0 - 1.0
            for x in 0..<cols {
                let nx = (Double(x) / Double(cols - 1)) * 2.0 - 1.0
                let w1 = sin(nx * 3.4 - time * 1.9 + ny * 1.2)
                let w2 = cos(ny * 2.8 + time * 1.3 - nx * 1.6)
                let dist = sqrt(nx * nx * 0.6 + ny * ny)
                let v = (w1 * 0.55 + w2 * 0.45) * max(0.15, 1.0 - dist * 0.55)
                let norm = min(1.0, max(0.0, (v + 1.0) * 0.5))
                let idx = Int(norm * maxIdx)
                line.append(ramp[idx])
            }
            lines.append(line)
        }
        return lines.joined(separator: "\n")
    }

    private static func renderTorus(time: Double, cols: Int, rows: Int) -> String {
        let a = time * 0.9
        let b = time * 0.55
        let cosA = cos(a), sinA = sin(a)
        let cosB = cos(b), sinB = sin(b)

        var output = Array(repeating: Character(" "), count: cols * rows)
        var zBuffer = Array(repeating: 0.0, count: cols * rows)
        let shade: [Character] = Array(".,-~:;=!*#$@")

        var theta = 0.0
        while theta < Double.pi * 2.0 {
            let cosT = cos(theta), sinT = sin(theta)
            var phi = 0.0
            while phi < Double.pi * 2.0 {
                let cosP = cos(phi), sinP = sin(phi)
                let circleX = 2.0 + cosT
                let circleY = sinT

                let x = circleX * (cosB * cosP + sinA * sinB * sinP) - circleY * cosA * sinB
                let y = circleX * (sinB * cosP - sinA * cosB * sinP) + circleY * cosA * cosB
                let z = 5.0 + cosA * circleX * sinP + circleY * sinA
                let ooz = 1.0 / z

                let xp = Int(Double(cols) / 2.0 + 18.0 * ooz * x)
                let yp = Int(Double(rows) / 2.0 - 9.0 * ooz * y)

                let lum = cosP * cosT * sinB - cosA * cosT * sinP - sinA * sinT + cosB * (cosA * sinT - cosT * sinA * sinP)
                if yp >= 0 && yp < rows && xp >= 0 && xp < cols {
                    let pos = yp * cols + xp
                    if ooz > zBuffer[pos] {
                        zBuffer[pos] = ooz
                        let idx = min(shade.count - 1, max(0, Int(lum * 8.0)))
                        output[pos] = shade[idx]
                    }
                }
                phi += 0.14
            }
            theta += 0.22
        }

        var lines: [String] = []
        lines.reserveCapacity(rows)
        for r in 0..<rows {
            let start = r * cols
            lines.append(String(output[start..<(start + cols)]))
        }
        return lines.joined(separator: "\n")
    }

    private static func renderBridgePulse(time: Double, cols: Int, rows: Int) -> String {
        let maxIdx = Double(ramp.count - 1)
        var lines: [String] = []
        lines.reserveCapacity(rows)

        for y in 0..<rows {
            var line = ""
            line.reserveCapacity(cols)
            let ny = (Double(y) / Double(rows - 1)) * 2.0 - 1.0
            for x in 0..<cols {
                let nx = (Double(x) / Double(cols - 1)) * 2.0 - 1.0
                let dLeft = sqrt((nx + 0.72) * (nx + 0.72) + ny * ny)
                let dRight = sqrt((nx - 0.72) * (nx - 0.72) + ny * ny)
                let r1 = sin(dLeft * 11.0 - time * 3.2) * exp(-dLeft * 1.3)
                let r2 = sin(dRight * 11.0 - time * 3.2 + 1.1) * exp(-dRight * 1.3)
                let beam = exp(-abs(ny) * 6.0) * (0.5 + 0.5 * sin(nx * 8.0 - time * 4.0)) * 0.65
                let norm = min(1.0, max(0.0, (r1 + r2) * 0.45 + beam + 0.18))
                line.append(ramp[Int(norm * maxIdx)])
            }
            lines.append(line)
        }
        return lines.joined(separator: "\n")
    }
}
#endif
