#if canImport(UIKit)
import Foundation
import SwiftUI

/// Calm, native SwiftUI ASCII stage that reflects live PCBridge connection status,
/// local time of day (night stars + moon reflection, dawn/dusk sun, daytime parallax clouds),
/// live device link telemetry, signal interference, and a real-time orbital clock.
public struct AsciiStageView: View {
    public let isConnected: Bool
    public let pcName: String
    public let queuedCount: Int

    private static let sceneCount = 4
    private static let cols = 48
    private static let rows = 18
    @State private var sceneIndex: Int = Int.random(in: 0..<4)

    public init(isConnected: Bool, pcName: String, queuedCount: Int) {
        self.isConnected = isConnected
        self.pcName = pcName
        self.queuedCount = queuedCount
    }

    public var body: some View {
        GeometryReader { geo in
            let availW = max(160, geo.size.width - 20)
            let availH = max(110, geo.size.height - 38)
            let fontByW = availW / (CGFloat(Self.cols) * 0.61)
            let fontByH = availH / (CGFloat(Self.rows) * 1.22)
            let fontSize = max(6.5, min(fontByW, fontByH, 10.5))

            TimelineView(.periodic(from: .now, by: 1.0 / 10.0)) { context in
                let now = context.date
                let frame = LiveAsciiRenderer.render(
                    scene: sceneIndex,
                    date: now,
                    isConnected: isConnected,
                    pcName: pcName,
                    queuedCount: queuedCount,
                    cols: Self.cols,
                    rows: Self.rows
                )

                VStack(spacing: 0) {
                    Spacer(minLength: 4)
                    Text(frame)
                        .font(.system(size: fontSize, weight: .regular, design: .monospaced))
                        .foregroundStyle(isConnected ? Color.primary.opacity(0.72) : Color.primary.opacity(0.42))
                        .lineSpacing(1.2)
                        .multilineTextAlignment(.leading)
                        .fixedSize(horizontal: true, vertical: true)
                    Spacer(minLength: 4)

                    HStack {
                        Text(Self.dayPhaseLabel(for: now))
                            .font(.system(size: 11, weight: .regular, design: .monospaced))
                            .foregroundStyle(Color.primary.opacity(0.34))
                        Spacer()
                        Text(Self.clockLabel(for: now))
                            .font(.system(size: 11, weight: .regular, design: .monospaced))
                            .monospacedDigit()
                            .foregroundStyle(Color.primary.opacity(0.38))
                    }
                    .padding(.horizontal, 16)
                    .padding(.bottom, 10)
                }
                .frame(width: geo.size.width, height: geo.size.height)
            }
        }
        .dynamicTypeSize(.medium)
        .task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(20))
                guard !Task.isCancelled else { break }
                let choices = (0..<Self.sceneCount).filter { $0 != sceneIndex }
                if let next = choices.randomElement() {
                    sceneIndex = next
                }
            }
        }
        .accessibilityHidden(true)
    }

    private static func dayPhaseLabel(for date: Date) -> String {
        let hour = Calendar.current.component(.hour, from: date)
        switch hour {
        case 5..<9: return "dawn"
        case 9..<17: return "day"
        case 17..<20: return "dusk"
        default: return "night"
        }
    }

    private static func clockLabel(for date: Date) -> String {
        clockFormatter.string(from: date)
    }

    private static let clockFormatter: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "EEE HH:mm"
        return f
    }()
}

enum LiveAsciiRenderer {
    // Strictly 7-bit ASCII characters so every glyph has identical advance width in SF Mono
    private static let denseRamp: [Character] = Array(" .,:;-~=+*#%@")

    static func render(
        scene: Int,
        date: Date,
        isConnected: Bool,
        pcName: String,
        queuedCount: Int,
        cols: Int,
        rows: Int
    ) -> String {
        let t = date.timeIntervalSinceReferenceDate
        switch scene {
        case 0:
            return renderTimeSky(date: date, time: t, isConnected: isConnected, cols: cols, rows: rows)
        case 1:
            return renderLiveLink(time: t, isConnected: isConnected, pcName: pcName, queuedCount: queuedCount, cols: cols, rows: rows)
        case 2:
            return renderSignalWave(time: t * (isConnected ? 1.0 : 0.45), isConnected: isConnected, cols: cols, rows: rows)
        default:
            return renderOrbitalClock(date: date, time: t, isConnected: isConnected, cols: cols, rows: rows)
        }
    }

    // Scene 0: Detailed Time-of-Day Landscape (sky, mountains, pines, lake reflection)
    private static func renderTimeSky(
        date: Date,
        time: Double,
        isConnected: Bool,
        cols: Int,
        rows: Int
    ) -> String {
        let hour = Calendar.current.component(.hour, from: date)
        var grid = Array(repeating: Character(" "), count: cols * rows)
        let horizon = rows - 5
        var shimmerX: Int?

        if hour >= 20 || hour < 6 {
            // Night: dense twinkling starfield + shooting star + detailed crescent moon
            for i in 0..<42 {
                let x = (i * 17 + 3) % cols
                let y = (i * 7 + 1) % max(1, horizon - 2)
                let twinkle = sin(time * (0.9 + Double(i % 5) * 0.35) + Double(i) * 1.7)
                grid[y * cols + x] = twinkle > 0.65 ? "*" : (twinkle > 0.1 ? "+" : (twinkle > -0.4 ? "." : ":"))
            }

            // Occasional shooting star every ~7s
            let meteorPhase = time.truncatingRemainder(dividingBy: 7.0)
            if meteorPhase < 1.2 {
                let p = meteorPhase / 1.2
                let sx = Int(4.0 + p * 22.0)
                let sy = Int(1.0 + p * 4.0)
                put(&grid, cols: cols, rows: rows, x: sx - 3, y: sy - 1, text: ".")
                put(&grid, cols: cols, rows: rows, x: sx - 2, y: sy - 1, text: "-")
                put(&grid, cols: cols, rows: rows, x: sx - 1, y: sy, text: "=")
                put(&grid, cols: cols, rows: rows, x: sx, y: sy, text: "*")
            }

            let mx = cols - 12
            shimmerX = mx + 4
            put(&grid, cols: cols, rows: rows, x: mx, y: 1, text: "   _..._ ")
            put(&grid, cols: cols, rows: rows, x: mx, y: 2, text: " .' .-'` ")
            put(&grid, cols: cols, rows: rows, x: mx, y: 3, text: "/  :     ")
            put(&grid, cols: cols, rows: rows, x: mx, y: 4, text: "|  :     ")
            put(&grid, cols: cols, rows: rows, x: mx, y: 5, text: "\\  '-.   ")
            put(&grid, cols: cols, rows: rows, x: mx, y: 6, text: " '.__.'` ")
        } else if hour < 9 || hour >= 17 {
            // Dawn / Dusk: detailed sun with animated rays + high wispy clouds
            let cx = cols / 2 - 6
            let cy = max(3, horizon - 4)
            shimmerX = cx + 6
            let rayToggle = Int(time * 1.8) % 2 == 0
            put(&grid, cols: cols, rows: rows, x: cx, y: cy - 2, text: rayToggle ? "  \\   |   /  " : "   \\  |  /   ")
            put(&grid, cols: cols, rows: rows, x: cx, y: cy - 1, text: rayToggle ? " - .-=o=-. - " : "  ..-=O=-..  ")
            put(&grid, cols: cols, rows: rows, x: cx, y: cy,     text: "  /::###::\\  ")
            put(&grid, cols: cols, rows: rows, x: cx, y: cy + 1, text: " |::#####::| ")
            put(&grid, cols: cols, rows: rows, x: cx, y: cy + 2, text: " ----------- ")

            let wisp1 = Int(time * 0.9) % (cols + 14) - 7
            let wisp2 = Int(time * 0.6 + 22) % (cols + 14) - 7
            put(&grid, cols: cols, rows: rows, x: wisp1, y: 2, text: "~--..__..--~")
            put(&grid, cols: cols, rows: rows, x: wisp2, y: 4, text: ".-~-..-~-.")
        } else {
            // Day: parallax fluffy clouds + distant flapping birds + subtle sun corner
            put(&grid, cols: cols, rows: rows, x: cols - 9, y: 1, text: " \\ | / ")
            put(&grid, cols: cols, rows: rows, x: cols - 9, y: 2, text: "- (O) -")
            put(&grid, cols: cols, rows: rows, x: cols - 9, y: 3, text: " / | \\ ")

            let d1 = Int(time * 1.3) % (cols + 16) - 8
            let d2 = Int(time * 0.75 + 24) % (cols + 16) - 8
            let d3 = Int(time * 0.45 + 10) % (cols + 16) - 8

            put(&grid, cols: cols, rows: rows, x: d1, y: 2, text: "   .--.   ")
            put(&grid, cols: cols, rows: rows, x: d1, y: 3, text: " .-(  )-. ")
            put(&grid, cols: cols, rows: rows, x: d1, y: 4, text: "(___.___)")

            put(&grid, cols: cols, rows: rows, x: d2, y: 5, text: "  .--..-. ")
            put(&grid, cols: cols, rows: rows, x: d2, y: 6, text: " (  ~  ~ )")
            put(&grid, cols: cols, rows: rows, x: d2, y: 7, text: "  '----'-'")

            put(&grid, cols: cols, rows: rows, x: d3, y: 1, text: " .--.")
            put(&grid, cols: cols, rows: rows, x: d3, y: 2, text: "(____)")

            // Two small gliding birds
            let bx = Int(time * 2.2) % (cols + 6) - 3
            let flap = Int(time * 4.0) % 2 == 0
            put(&grid, cols: cols, rows: rows, x: bx, y: 4, text: flap ? "v" : "~")
            put(&grid, cols: cols, rows: rows, x: bx + 3, y: 3, text: flap ? "~" : "v")
        }

        // Layered distant mountain silhouette + shaded slopes
        let peaks: [(Int, Int)] = [(6, 4), (16, 5), (27, 3), (38, 5), (46, 3)]
        for x in 0..<cols {
            var maxH = 0
            for (px, ph) in peaks {
                let h = ph - abs(x - px) / 2
                if h > maxH { maxH = h }
            }
            let topY = max(2, horizon - maxH)
            if maxH > 0 {
                for y in topY..<horizon {
                    if y == topY {
                        grid[y * cols + x] = "^"
                    } else if y == topY + 1 {
                        grid[y * cols + x] = (x % 2 == 0) ? "/" : "\\"
                    } else {
                        grid[y * cols + x] = (x + y) % 3 == 0 ? ":" : "."
                    }
                }
            }
            // Shoreline + pine silhouettes
            grid[horizon * cols + x] = (x % 7 == 2 || x % 11 == 5) ? "^" : "_"
        }

        // Animated water surface with shimmering reflection column
        for y in (horizon + 1)..<rows {
            let depth = y - horizon
            for x in 0..<cols {
                let w = sin(Double(x) * 0.38 - time * (isConnected ? 1.9 : 0.75) + Double(y) * 1.45)
                var ch: Character = w > 0.65 ? "~" : (w > 0.15 ? "-" : (w > -0.35 ? "." : " "))
                if let sx = shimmerX {
                    let spread = depth + 1
                    if abs(x - sx) <= spread && sin(time * 3.2 + Double(y) * 2.1 + Double(x) * 0.7) > -0.15 {
                        ch = (abs(x - sx) <= 1) ? "=" : (w > 0 ? "~" : "-")
                    }
                }
                grid[y * cols + x] = ch
            }
        }

        return joinGrid(grid, cols: cols, rows: rows)
    }

    // Scene 1: Detailed Live PCBridge Link Visualizer (iPhone <-> PC + telemetry waveform)
    private static func renderLiveLink(
        time: Double,
        isConnected: Bool,
        pcName: String,
        queuedCount: Int,
        cols: Int,
        rows: Int
    ) -> String {
        var grid = Array(repeating: Character(" "), count: cols * rows)
        let midY = rows / 2
        let shortPC = String(pcName.prefix(12))

        // Top heartbeat / signal telemetry bar
        let header = isConnected ? "TX/RX LIVE" : "STANDBY"
        put(&grid, cols: cols, rows: rows, x: 2, y: 1, text: "[\(header)]")
        for x in 16..<(cols - 2) {
            let phase = Double(x) * 0.42 - time * (isConnected ? 3.5 : 1.0)
            let v = sin(phase) * cos(phase * 0.45)
            grid[1 * cols + x] = v > 0.55 ? "^" : (v > 0.1 ? "~" : (v > -0.35 ? "-" : "_"))
        }

        // Left: detailed iPhone outline
        let lx = 2
        put(&grid, cols: cols, rows: rows, x: lx, y: midY - 4, text: ".-------.")
        put(&grid, cols: cols, rows: rows, x: lx, y: midY - 3, text: "|  ===  |")
        put(&grid, cols: cols, rows: rows, x: lx, y: midY - 2, text: "|  iOS  |")
        let bars = isConnected ? " .::| " : " .... "
        put(&grid, cols: cols, rows: rows, x: lx, y: midY - 1, text: "| \(bars)|")
        put(&grid, cols: cols, rows: rows, x: lx, y: midY,     text: "| [===] |")
        put(&grid, cols: cols, rows: rows, x: lx, y: midY + 1, text: "|  ___  |")
        put(&grid, cols: cols, rows: rows, x: lx, y: midY + 2, text: "'-------'")

        // Right: detailed PC monitor + stand + tower
        let rx = cols - 15
        let led = (isConnected && Int(time * 3.0) % 2 == 0) ? "*" : "."
        put(&grid, cols: cols, rows: rows, x: rx, y: midY - 4, text: "+---------+")
        put(&grid, cols: cols, rows: rows, x: rx, y: midY - 3, text: "| PC      |")
        put(&grid, cols: cols, rows: rows, x: rx, y: midY - 2, text: "| >_  [\(led)] |")
        put(&grid, cols: cols, rows: rows, x: rx, y: midY - 1, text: "| ======= |")
        put(&grid, cols: cols, rows: rows, x: rx, y: midY,     text: "+----+----+")
        put(&grid, cols: cols, rows: rows, x: rx, y: midY + 1, text: "   __|__   ")
        put(&grid, cols: cols, rows: rows, x: rx, y: midY + 2, text: "  [_____]  ")

        // Middle: animated radio arcs + dual packet lanes
        let startX = lx + 10
        let endX = rx - 1
        let span = max(4, endX - startX)

        if isConnected {
            let arcTick = Int(time * 4.0) % 3
            if arcTick >= 0 {
                put(&grid, cols: cols, rows: rows, x: startX, y: midY - 3, text: ")")
                put(&grid, cols: cols, rows: rows, x: endX - 1, y: midY - 3, text: "(")
            }
            if arcTick >= 1 {
                put(&grid, cols: cols, rows: rows, x: startX + 1, y: midY - 3, text: ")")
                put(&grid, cols: cols, rows: rows, x: endX - 2, y: midY - 3, text: "(")
            }

            let p1 = Int(time * 10.0) % span
            let p2 = (span - 1) - (Int(time * 7.5) % span)
            for i in 0..<span {
                let x = startX + i
                // Upper lane: iOS -> PC
                if i == p1 {
                    grid[(midY - 2) * cols + x] = ">"
                } else if i == (p1 + span - 1) % span {
                    grid[(midY - 2) * cols + x] = "="
                } else if i == (p1 + span - 2) % span {
                    grid[(midY - 2) * cols + x] = ":"
                } else {
                    grid[(midY - 2) * cols + x] = "-"
                }

                // Middle guide rail
                grid[(midY - 1) * cols + x] = (i % 4 == 0) ? "+" : "."

                // Lower lane: PC -> iOS
                if i == p2 {
                    grid[midY * cols + x] = "<"
                } else if i == (p2 + 1) % span {
                    grid[midY * cols + x] = "="
                } else if i == (p2 + 2) % span {
                    grid[midY * cols + x] = ":"
                } else {
                    grid[midY * cols + x] = "-"
                }
            }

            let status = "linked // \(shortPC)"
            put(&grid, cols: cols, rows: rows, x: max(0, (cols - status.count) / 2), y: rows - 2, text: status)
        } else {
            let scanPos = Int(time * 4.0) % span
            for i in 0..<span {
                let x = startX + i
                grid[(midY - 1) * cols + x] = (i == scanPos) ? "o" : (i % 2 == 0 ? "." : " ")
            }
            let status = queuedCount > 0 ? "offline // \(queuedCount) queued" : "standby // \(shortPC)"
            put(&grid, cols: cols, rows: rows, x: max(0, (cols - status.count) / 2), y: rows - 2, text: status)
        }

        // Subtle bottom ruler
        for x in 2..<(cols - 2) {
            grid[(rows - 4) * cols + x] = (x % 6 == 0) ? "+" : "-"
        }
        return joinGrid(grid, cols: cols, rows: rows)
    }

    // Scene 2: Detailed Dual-Node Signal Interference Field
    private static func renderSignalWave(
        time: Double,
        isConnected: Bool,
        cols: Int,
        rows: Int
    ) -> String {
        let maxIdx = Double(denseRamp.count - 1)
        var grid = Array(repeating: Character(" "), count: cols * rows)

        let ax = -0.52 + cos(time * 0.4) * 0.08
        let ay = sin(time * 0.5) * 0.14
        let bx = 0.52 + sin(time * 0.35) * 0.08
        let by = cos(time * 0.45) * 0.14

        for y in 1..<(rows - 1) {
            let ny = (Double(y) / Double(rows - 1)) * 2.0 - 1.0
            for x in 1..<(cols - 1) {
                let nx = (Double(x) / Double(cols - 1)) * 2.0 - 1.0
                let d1 = sqrt((nx - ax) * (nx - ax) * 1.4 + (ny - ay) * (ny - ay))
                let d2 = sqrt((nx - bx) * (nx - bx) * 1.4 + (ny - by) * (ny - by))

                let w1 = sin(d1 * 11.0 - time * 2.8) / (1.0 + d1 * 1.1)
                let w2 = isConnected ? (sin(d2 * 11.0 - time * 2.4) / (1.0 + d2 * 1.1)) : 0.0
                let v = (w1 + w2) * (isConnected ? 0.62 : 0.85)
                let norm = min(1.0, max(0.0, (v + 1.0) * 0.5))
                grid[y * cols + x] = denseRamp[Int(norm * maxIdx)]
            }
        }

        // Minimal corner reticles
        put(&grid, cols: cols, rows: rows, x: 0, y: 0, text: "+--")
        put(&grid, cols: cols, rows: rows, x: cols - 3, y: 0, text: "--+")
        put(&grid, cols: cols, rows: rows, x: 0, y: rows - 1, text: "+--")
        put(&grid, cols: cols, rows: rows, x: cols - 3, y: rows - 1, text: "--+")
        return joinGrid(grid, cols: cols, rows: rows)
    }

    // Scene 3: Detailed Real-Time Orbital ASCII Clock
    private static func renderOrbitalClock(
        date: Date,
        time: Double,
        isConnected: Bool,
        cols: Int,
        rows: Int
    ) -> String {
        var grid = Array(repeating: Character(" "), count: cols * rows)
        let cx = Double(cols) * 0.5
        let cy = Double(rows) * 0.5
        let rx = Double(rows) * 0.82
        let ry = Double(rows) * 0.43

        // Outer orbital ring
        for step in 0..<72 {
            let a = Double(step) * (2.0 * .pi / 72.0)
            let x = Int((cx + cos(a) * rx).rounded())
            let y = Int((cy + sin(a) * ry).rounded())
            if x >= 0 && x < cols && y >= 0 && y < rows {
                grid[y * cols + x] = (step % 6 == 0) ? "+" : "."
            }
        }

        // Cardinal numerals
        put(&grid, cols: cols, rows: rows, x: Int(cx) - 1, y: max(0, Int((cy - ry).rounded()) - 1), text: "12")
        put(&grid, cols: cols, rows: rows, x: Int(cx), y: min(rows - 1, Int((cy + ry).rounded()) + 1), text: "6")
        put(&grid, cols: cols, rows: rows, x: min(cols - 1, Int((cx + rx).rounded()) + 2), y: Int(cy), text: "3")
        put(&grid, cols: cols, rows: rows, x: max(0, Int((cx - rx).rounded()) - 2), y: Int(cy), text: "9")

        // Real-time hands from local time
        let cal = Calendar.current
        let sec = Double(cal.component(.second, from: date)) + time.truncatingRemainder(dividingBy: 1.0)
        let minVal = Double(cal.component(.minute, from: date)) + sec / 60.0
        let hourVal = Double(cal.component(.hour, from: date) % 12) + minVal / 60.0

        drawHand(&grid, cols: cols, rows: rows, cx: cx, cy: cy, angle: (hourVal / 12.0) * 2.0 * .pi - .pi / 2.0, rx: rx * 0.46, ry: ry * 0.46, ch: "#")
        drawHand(&grid, cols: cols, rows: rows, cx: cx, cy: cy, angle: (minVal / 60.0) * 2.0 * .pi - .pi / 2.0, rx: rx * 0.72, ry: ry * 0.72, ch: "=")
        drawHand(&grid, cols: cols, rows: rows, cx: cx, cy: cy, angle: (sec / 60.0) * 2.0 * .pi - .pi / 2.0, rx: rx * 0.86, ry: ry * 0.86, ch: ":")

        // Orbiting satellite beacon
        let satAngle = time * (isConnected ? 1.4 : 0.5)
        for trail in 0..<4 {
            let a = satAngle - Double(trail) * 0.14
            let sx = Int((cx + cos(a) * (rx + 2.0)).rounded())
            let sy = Int((cy + sin(a) * (ry + 0.9)).rounded())
            if sx >= 0 && sx < cols && sy >= 0 && sy < rows {
                grid[sy * cols + sx] = trail == 0 ? "*" : (trail == 1 ? "+" : ".")
            }
        }

        // Center hub
        let hubChar: Character = (isConnected && Int(time * 2.0) % 2 == 0) ? "@" : "O"
        grid[Int(cy) * cols + Int(cx)] = hubChar

        return joinGrid(grid, cols: cols, rows: rows)
    }

    private static func drawHand(
        _ grid: inout [Character],
        cols: Int,
        rows: Int,
        cx: Double,
        cy: Double,
        angle: Double,
        rx: Double,
        ry: Double,
        ch: Character
    ) {
        let steps = 16
        for i in 1...steps {
            let frac = Double(i) / Double(steps)
            let x = Int((cx + cos(angle) * rx * frac).rounded())
            let y = Int((cy + sin(angle) * ry * frac).rounded())
            if x >= 0 && x < cols && y >= 0 && y < rows {
                grid[y * cols + x] = ch
            }
        }
    }

    private static func put(_ grid: inout [Character], cols: Int, rows: Int, x: Int, y: Int, text: String) {
        guard y >= 0 && y < rows else { return }
        for (i, ch) in text.enumerated() {
            let px = x + i
            if px >= 0 && px < cols {
                grid[y * cols + px] = ch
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
