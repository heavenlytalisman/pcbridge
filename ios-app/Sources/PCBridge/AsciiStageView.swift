#if canImport(UIKit)
import Foundation
import SwiftUI

/// Procedural ASCII animations inspired by the MIT-licensed ascii-magic.com/ascii library:
/// Wave Interference, Spinning Torus, Starfield Warp, Tesseract (4D hypercube), and Flow Field.
public struct AsciiStageView: View {
    public let isConnected: Bool
    private static let sceneCount = 5
    @State private var sceneIndex: Int = Int.random(in: 0..<5)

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
                rows: 18,
                speed: isConnected ? 1.0 : 0.45
            )

            Text(frame)
                .font(.system(size: 10, weight: .regular, design: .monospaced))
                .foregroundStyle(isConnected ? Color.primary.opacity(0.64) : Color.primary.opacity(0.32))
                .lineSpacing(1.5)
                .multilineTextAlignment(.center)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .padding(12)
        }
        .task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(18))
                guard !Task.isCancelled else { break }
                let choices = (0..<Self.sceneCount).filter { $0 != sceneIndex }
                if let next = choices.randomElement() {
                    sceneIndex = next
                }
            }
        }
        .accessibilityHidden(true)
    }
}

enum AsciiRenderer {
    private static let shadeBlocks: [Character] = Array(" ·░▒▓█")

    static func render(scene: Int, time: Double, cols: Int, rows: Int, speed: Double) -> String {
        let t = time * speed
        switch scene {
        case 1:
            return renderSpinningTorus(time: t, cols: cols, rows: rows)
        case 2:
            return renderStarfieldWarp(time: t, cols: cols, rows: rows)
        case 3:
            return renderTesseract(time: t, cols: cols, rows: rows)
        case 4:
            return renderFlowField(time: t, cols: cols, rows: rows)
        default:
            return renderWaveInterference(time: t, cols: cols, rows: rows)
        }
    }

    // 1. Wave Interference (two oscillating point sources with block-shade ripples)
    private static func renderWaveInterference(time: Double, cols: Int, rows: Int) -> String {
        let maxIdx = Double(shadeBlocks.count - 1)
        let sep = 0.52 + 0.16 * sin(time * 0.45)
        let s1x = -sep, s2x = sep
        var lines: [String] = []
        lines.reserveCapacity(rows)

        for y in 0..<rows {
            var line = ""
            line.reserveCapacity(cols)
            let ny = (Double(y) / Double(rows - 1)) * 2.0 - 1.0
            for x in 0..<cols {
                let nx = (Double(x) / Double(cols - 1)) * 2.0 - 1.0
                let d1 = sqrt((nx - s1x) * (nx - s1x) * 1.4 + ny * ny)
                let d2 = sqrt((nx - s2x) * (nx - s2x) * 1.4 + ny * ny)
                if d1 < 0.085 || d2 < 0.085 {
                    line.append("●")
                    continue
                }
                let w = (sin(d1 * 14.0 - time * 3.4) + sin(d2 * 14.0 - time * 3.4)) * 0.5
                let env = max(0.0, 1.0 - min(d1, d2) * 0.42)
                let norm = min(1.0, max(0.0, (w * env + 1.0) * 0.5))
                line.append(shadeBlocks[Int(norm * maxIdx)])
            }
            lines.append(line)
        }
        return lines.joined(separator: "\n")
    }

    // 2. Spinning Torus (monochrome 3D donut on two axes)
    private static func renderSpinningTorus(time: Double, cols: Int, rows: Int) -> String {
        let a = time * 0.85
        let b = time * 0.52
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
                let yp = Int(Double(rows) / 2.0 - 9.5 * ooz * y)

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

        return joinGrid(output, cols: cols, rows: rows)
    }

    // 3. Starfield Warp (radial expanding directional streaks ─╲│╱ + ·•●)
    private static func renderStarfieldWarp(time: Double, cols: Int, rows: Int) -> String {
        var grid = Array(repeating: Character(" "), count: cols * rows)
        let cx = Double(cols) * 0.5
        let cy = Double(rows) * 0.5
        let starCount = 72

        for i in 0..<starCount {
            // Deterministic pseudo-random angle & phase per star
            let angle = (Double(i) * 2.399963229728653) // golden angle
            let phase = Double((i * 37) % 100) / 100.0
            let z = 1.0 - ((time * 0.32 + phase).truncatingRemainder(dividingBy: 1.0))
            let depth = max(0.06, z)
            let radius = 0.55 / depth

            let sx = cx + cos(angle) * radius * 2.1
            let sy = cy + sin(angle) * radius * 0.95
            let ix = Int(sx.rounded())
            let iy = Int(sy.rounded())
            guard ix >= 0 && ix < cols && iy >= 0 && iy < rows else { continue }

            let tip: Character = depth < 0.25 ? "●" : (depth < 0.55 ? "•" : "·")
            grid[iy * cols + ix] = tip

            // Directional streak behind closer stars
            if depth < 0.45 {
                let tailX = Int((cx + cos(angle) * (radius - 1.2) * 2.1).rounded())
                let tailY = Int((cy + sin(angle) * (radius - 1.2) * 0.95).rounded())
                if tailX >= 0 && tailX < cols && tailY >= 0 && tailY < rows && (tailX != ix || tailY != iy) {
                    grid[tailY * cols + tailX] = directionalGlyph(dx: sx - cx, dy: (sy - cy) * 2.0)
                }
            }
        }
        return joinGrid(grid, cols: cols, rows: rows)
    }

    // 4. Tesseract (4D hypercube wireframe rotating in XW & YZ planes)
    private static func renderTesseract(time: Double, cols: Int, rows: Int) -> String {
        var grid = Array(repeating: Character(" "), count: cols * rows)
        let a = time * 0.65
        let b = time * 0.42
        let cosA = cos(a), sinA = sin(a)
        let cosB = cos(b), sinB = sin(b)

        // 16 vertices of a 4D hypercube (-1 or +1 in x, y, z, w)
        var projected: [(Double, Double)] = []
        projected.reserveCapacity(16)

        for i in 0..<16 {
            var x = (i & 1) == 0 ? -1.0 : 1.0
            var y = (i & 2) == 0 ? -1.0 : 1.0
            var z = (i & 4) == 0 ? -1.0 : 1.0
            var w = (i & 8) == 0 ? -1.0 : 1.0

            // XW rotation
            let nx = x * cosA - w * sinA
            let nw = x * sinA + w * cosA
            x = nx; w = nw

            // YZ rotation
            let ny = y * cosB - z * sinB
            let nz = y * sinB + z * cosB
            y = ny; z = nz

            // 4D -> 3D -> 2D perspective projection
            let p4 = 1.0 / (2.7 - w)
            let x3 = x * p4
            let y3 = y * p4
            let z3 = z * p4
            let p3 = 1.0 / (2.4 - z3)

            let sx = Double(cols) * 0.5 + x3 * p3 * 24.0
            let sy = Double(rows) * 0.5 + y3 * p3 * 11.5
            projected.append((sx, sy))
        }

        // Draw all 32 edges (pairs differing by exactly 1 bit)
        for i in 0..<16 {
            for bit in 0..<4 {
                let j = i ^ (1 << bit)
                if j > i {
                    drawLine(&grid, cols: cols, rows: rows, from: projected[i], to: projected[j])
                }
            }
        }

        // Draw vertex dots on top
        for (px, py) in projected {
            let ix = Int(px.rounded())
            let iy = Int(py.rounded())
            if ix >= 0 && ix < cols && iy >= 0 && iy < rows {
                grid[iy * cols + ix] = "●"
            }
        }

        return joinGrid(grid, cols: cols, rows: rows)
    }

    // 5. Flow Field (smooth directional streamlines ─╲│╱)
    private static func renderFlowField(time: Double, cols: Int, rows: Int) -> String {
        var lines: [String] = []
        lines.reserveCapacity(rows)
        for y in 0..<rows {
            var line = ""
            line.reserveCapacity(cols)
            let ny = Double(y) / Double(rows)
            for x in 0..<cols {
                let nx = Double(x) / Double(cols)
                let angle = sin(nx * 5.0 + time * 0.7) * 1.4
                    + cos(ny * 4.5 - time * 0.55) * 1.4
                    + sin((nx + ny) * 3.2 + time * 0.4)
                let mag = 0.5 + 0.5 * sin(nx * 3.0 - ny * 3.0 + time * 0.9)
                if mag < 0.24 {
                    line.append(" ")
                } else if mag < 0.42 {
                    line.append("·")
                } else {
                    line.append(directionalGlyph(dx: cos(angle), dy: sin(angle)))
                }
            }
            lines.append(line)
        }
        return lines.joined(separator: "\n")
    }

    private static func directionalGlyph(dx: Double, dy: Double) -> Character {
        let a = atan2(dy, dx)
        let norm = (a + Double.pi).truncatingRemainder(dividingBy: Double.pi) // 0..pi
        let sector = Int((norm / Double.pi * 4.0 + 0.5).rounded(.down)) % 4
        switch sector {
        case 0: return "─"
        case 1: return "╲"
        case 2: return "│"
        default: return "╱"
        }
    }

    private static func drawLine(
        _ grid: inout [Character],
        cols: Int,
        rows: Int,
        from: (Double, Double),
        to: (Double, Double)
    ) {
        let dx = to.0 - from.0
        let dy = to.1 - from.1
        let steps = max(1, Int(max(abs(dx), abs(dy)).rounded()))
        let glyph = directionalGlyph(dx: dx, dy: dy * 1.9)
        for s in 1..<steps {
            let frac = Double(s) / Double(steps)
            let ix = Int((from.0 + dx * frac).rounded())
            let iy = Int((from.1 + dy * frac).rounded())
            if ix >= 0 && ix < cols && iy >= 0 && iy < rows && grid[iy * cols + ix] == " " {
                grid[iy * cols + ix] = glyph
            }
        }
    }

    private static func joinGrid(_ grid: [Character], cols: Int, rows: Int) -> String {
        var lines: [String] = []
        lines.reserveCapacity(rows)
        for r in 0..<rows {
            let start = r * cols
            lines.append(String(grid[start..<(start + cols)]))
        }
        return lines.joined(separator: "\n")
    }
}
#endif
