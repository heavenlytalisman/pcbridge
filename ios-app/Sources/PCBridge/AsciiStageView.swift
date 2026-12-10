#if canImport(UIKit)
import Foundation
import SwiftUI

/// Calm, native SwiftUI ASCII stage that reflects live PCBridge connection status,
/// local time of day (night stars, dawn/dusk horizon, daytime clouds), and queued drafts.
public struct AsciiStageView: View {
    public let isConnected: Bool
    public let pcName: String
    public let queuedCount: Int

    private static let sceneCount = 3
    private static let cols = 34
    private static let rows = 13
    @State private var sceneIndex: Int = Int.random(in: 0..<3)

    public init(isConnected: Bool, pcName: String, queuedCount: Int) {
        self.isConnected = isConnected
        self.pcName = pcName
        self.queuedCount = queuedCount
    }

    public var body: some View {
        GeometryReader { geo in
            let availW = max(160, geo.size.width - 24)
            let availH = max(100, geo.size.height - 44)
            let fontByW = availW / (CGFloat(Self.cols) * 0.62)
            let fontByH = availH / (CGFloat(Self.rows) * 1.28)
            let fontSize = max(7.5, min(fontByW, fontByH, 12.0))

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
                        .foregroundStyle(isConnected ? Color.primary.opacity(0.68) : Color.primary.opacity(0.38))
                        .lineSpacing(2.0)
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
                    .padding(.bottom, 12)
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
    private static let waveRamp: [Character] = Array(" .:-=+*#%@")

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
        default:
            return renderSignalWave(time: t * (isConnected ? 1.0 : 0.4), cols: cols, rows: rows)
        }
    }

    // Scene 0: Time-of-day living sky (pure 7-bit ASCII)
    private static func renderTimeSky(
        date: Date,
        time: Double,
        isConnected: Bool,
        cols: Int,
        rows: Int
    ) -> String {
        let hour = Calendar.current.component(.hour, from: date)
        var grid = Array(repeating: Character(" "), count: cols * rows)
        let horizon = rows - 4

        if hour >= 20 || hour < 6 {
            // Night: twinkling stars + crescent moon
            for i in 0..<24 {
                let x = (i * 13 + 2) % cols
                let y = (i * 5 + 1) % max(1, horizon - 1)
                let twinkle = sin(time * (1.1 + Double(i % 4) * 0.35) + Double(i))
                grid[y * cols + x] = twinkle > 0.55 ? "*" : (twinkle > -0.15 ? "+" : ".")
            }
            let mx = cols - 8
            put(&grid, cols: cols, rows: rows, x: mx, y: 1, text: " _.._")
            put(&grid, cols: cols, rows: rows, x: mx, y: 2, text: "/ .-'")
            put(&grid, cols: cols, rows: rows, x: mx, y: 3, text: "\\ '-.")
            put(&grid, cols: cols, rows: rows, x: mx, y: 4, text: " '--'")
        } else if hour < 9 || hour >= 17 {
            // Dawn / Dusk: low sun over horizon
            let cx = cols / 2 - 4
            let cy = max(2, horizon - 3)
            let rays = Int(time * 2.0) % 2 == 0 ? "\\  |  /" : " \\ | / "
            put(&grid, cols: cols, rows: rows, x: cx, y: cy - 1, text: rays)
            put(&grid, cols: cols, rows: rows, x: cx, y: cy, text: " .-=-. ")
            put(&grid, cols: cols, rows: rows, x: cx, y: cy + 1, text: "/:::::\\")
            put(&grid, cols: cols, rows: rows, x: cx, y: cy + 2, text: "-------")
        } else {
            // Day: drifting clouds
            let drift1 = Int(time * 1.4) % (cols + 10) - 5
            let drift2 = Int(time * 0.9 + 14) % (cols + 10) - 5
            put(&grid, cols: cols, rows: rows, x: drift1, y: 2, text: " .---.")
            put(&grid, cols: cols, rows: rows, x: drift1 - 1, y: 3, text: "(  ~  )")
            put(&grid, cols: cols, rows: rows, x: drift2, y: 5, text: " .--.")
            put(&grid, cols: cols, rows: rows, x: drift2 - 1, y: 6, text: "(____)")
        }

        // Horizon + gentle animated water ripples below
        for x in 0..<cols {
            let hill = Int((sin(Double(x) * 0.24) + cos(Double(x) * 0.13)) * 0.7)
            let hy = max(1, min(rows - 4, horizon + hill))
            grid[hy * cols + x] = "_"
        }
        for y in (horizon + 1)..<rows {
            for x in 0..<cols {
                let w = sin(Double(x) * 0.45 - time * (isConnected ? 1.8 : 0.7) + Double(y) * 1.3)
                grid[y * cols + x] = w > 0.65 ? "~" : (w > 0.15 ? "-" : (w > -0.35 ? "." : " "))
            }
        }
        return joinGrid(grid, cols: cols, rows: rows)
    }

    // Scene 1: Live PCBridge link visualizer (pure 7-bit ASCII)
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
        let shortPC = String(pcName.prefix(8))

        put(&grid, cols: cols, rows: rows, x: 1, y: midY - 2, text: "+-----+")
        put(&grid, cols: cols, rows: rows, x: 1, y: midY - 1, text: "| iOS |")
        put(&grid, cols: cols, rows: rows, x: 1, y: midY,     text: "|  o  |")
        put(&grid, cols: cols, rows: rows, x: 1, y: midY + 1, text: "+-----+")

        let rx = cols - 10
        put(&grid, cols: cols, rows: rows, x: rx, y: midY - 2, text: "+-------+")
        put(&grid, cols: cols, rows: rows, x: rx, y: midY - 1, text: "|  PC   |")
        put(&grid, cols: cols, rows: rows, x: rx, y: midY,     text: "| ===== |")
        put(&grid, cols: cols, rows: rows, x: rx, y: midY + 1, text: "+-------+")

        let startX = 9
        let endX = rx - 1
        let span = max(1, endX - startX)
        if isConnected {
            let p1 = Int(time * 8.0) % span
            let p2 = (span - 1) - (Int(time * 6.0) % span)
            for i in 0..<span {
                let x = startX + i
                grid[(midY - 1) * cols + x] = (i == p1 || i == (p1 + 1) % span) ? ">" : "-"
                grid[midY * cols + x] = (i == p2 || i == (p2 + 1) % span) ? "<" : "-"
            }
            let status = "linked - \(shortPC)"
            put(&grid, cols: cols, rows: rows, x: max(0, (cols - status.count) / 2), y: midY + 4, text: status)
        } else {
            let dotPos = Int(time * 3.0) % span
            for i in 0..<span {
                let x = startX + i
                grid[midY * cols + x] = (i == dotPos) ? "o" : (i % 2 == 0 ? "." : " ")
            }
            let status = queuedCount > 0 ? "offline - \(queuedCount) queued" : "standby - \(shortPC)"
            put(&grid, cols: cols, rows: rows, x: max(0, (cols - status.count) / 2), y: midY + 4, text: status)
        }

        for x in 3..<(cols - 3) {
            let v = sin(Double(x) * 0.35 - time * (isConnected ? 2.2 : 0.7))
            grid[1 * cols + x] = v > 0.5 ? "~" : (v > -0.2 ? "." : " ")
        }
        return joinGrid(grid, cols: cols, rows: rows)
    }

    // Scene 2: Calm Signal Wave
    private static func renderSignalWave(time: Double, cols: Int, rows: Int) -> String {
        let maxIdx = Double(waveRamp.count - 1)
        var lines: [String] = []
        lines.reserveCapacity(rows)
        for y in 0..<rows {
            var line = ""
            line.reserveCapacity(cols)
            let ny = (Double(y) / Double(rows - 1)) * 2.0 - 1.0
            for x in 0..<cols {
                let nx = (Double(x) / Double(cols - 1)) * 2.0 - 1.0
                let w1 = sin(nx * 3.4 - time * 1.8 + ny * 1.2)
                let w2 = cos(ny * 2.8 + time * 1.2 - nx * 1.6)
                let dist = sqrt(nx * nx * 0.55 + ny * ny)
                let v = (w1 * 0.55 + w2 * 0.45) * max(0.15, 1.0 - dist * 0.55)
                let norm = min(1.0, max(0.0, (v + 1.0) * 0.5))
                line.append(waveRamp[Int(norm * maxIdx)])
            }
            lines.append(line)
        }
        return lines.joined(separator: "\n")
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
