// 用 release perf-probe 二进制采集测试窗口的 Rune 事件到提交帧耗时。
import AppKit
import ApplicationServices
import Foundation

struct ProbeError: Error, CustomStringConvertible {
    var description: String
    init(_ description: String) { self.description = description }
}

let searchWarmup = 6
let searchSamples = 32

func attribute(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(element, key as CFString, &value) == .success ? value : nil
}

// 去重遍历测试进程的 AX 树，支持系统窗口和 Rune 控件共存。
func find(_ root: AXUIElement, _ id: String) -> AXUIElement? {
    var pending = [root]
    var visited = Set<AXUIElement>()
    while let element = pending.popLast() {
        guard visited.insert(element).inserted else { continue }
        if attribute(element, kAXIdentifierAttribute) as? String == id { return element }
        let children = attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? []
        pending.append(contentsOf: children.reversed())
    }
    return nil
}

func wait<T>(_ description: String, until ready: () -> T?) throws -> T {
    let deadline = ProcessInfo.processInfo.systemUptime + 8
    repeat {
        if let result = ready() { return result }
        Thread.sleep(forTimeInterval: 0.004)
    } while ProcessInfo.processInfo.systemUptime < deadline
    throw ProbeError("Timed out waiting for \(description)")
}

struct TestWindow {
    let process: pid_t
    let report: URL
    var app: AXUIElement { AXUIElementCreateApplication(process) }

    func element(_ id: String) throws -> AXUIElement {
        try wait(id) { find(app, id) }
    }

    func press(_ id: String) throws {
        guard AXUIElementPerformAction(try element(id), kAXPressAction as CFString) == .success else {
            throw ProbeError("Could not press \(id)")
        }
    }

    func focus(_ id: String) throws {
        let target = try element(id)
        guard AXUIElementSetAttributeValue(target, kAXFocusedAttribute as CFString, kCFBooleanTrue) == .success else {
            throw ProbeError("Could not focus \(id)")
        }
        _ = try wait("focus on \(id)") {
            (attribute(target, kAXFocusedAttribute) as? Bool) == true ? true : nil
        }
    }

    func rows() throws -> ArraySlice<Substring> {
        try String(contentsOf: report, encoding: .utf8)
            .split(separator: "\n", omittingEmptySubsequences: false).dropLast()
    }

    // 只测按下后生效的第一帧，松开发生在验证并读取样本之后。
    func measureKey(_ code: CGKeyCode, text: String? = nil, check: () throws -> Void) throws -> FrameSample {
        guard let down = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true),
              let up = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false)
        else { throw ProbeError("Could not create keyboard event") }
        if let text {
            let units = Array(text.utf16)
            down.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
        }

        let before = try rows().count
        down.postToPid(process)
        defer {
            up.postToPid(process)
            // 让松开可能产生的帧留在本次采样之外，再开始下一次输入。
            Thread.sleep(forTimeInterval: 0.025)
        }
        try check()
        let after = try wait("Rune input report after \(before) samples") { () -> ArraySlice<Substring>? in
            guard let rows = try? rows(), rows.count > before else { return nil }
            return rows
        }
        guard after.count == before + 1 else {
            throw ProbeError("Ambiguous Rune input sample: \(after.dropFirst(before))")
        }
        return try FrameSample(after[before])
    }

    func requireQuery(_ expected: String, matches: Bool) throws {
        _ = try wait("birthplace query \(expected)") { () -> Bool? in
            guard let search = find(app, "birthplace-search"),
                  attribute(search, kAXValueAttribute) as? String == expected else { return nil }
            return (find(app, "birthplace-result-0") != nil) == matches ? true : nil
        }
    }
}

// 一次性生成独立应用标识，让 LaunchServices 区分测量实例与用户安装的知几。
func prepareBundle(_ binary: URL, in directory: URL) throws -> URL {
    let bundle = directory.appendingPathComponent("Zhiji Benchmark.app")
    let contents = bundle.appendingPathComponent("Contents")
    let macOS = contents.appendingPathComponent("MacOS")
    let executable = macOS.appendingPathComponent("zhiji")
    try FileManager.default.createDirectory(at: macOS, withIntermediateDirectories: true)
    try FileManager.default.copyItem(at: binary, to: executable)
    let info: [String: Any] = [
        "CFBundleIdentifier": "com.matharts.zhiji.benchmark.\(UUID().uuidString.lowercased())",
        "CFBundleName": "Zhiji Benchmark",
        "CFBundleExecutable": "zhiji",
        "CFBundlePackageType": "APPL",
        "CFBundleVersion": "1",
    ]
    let plist = try PropertyListSerialization.data(fromPropertyList: info, format: .xml, options: 0)
    try plist.write(to: contents.appendingPathComponent("Info.plist"))

    let signer = Process()
    signer.executableURL = URL(fileURLWithPath: "/usr/bin/codesign")
    signer.arguments = ["--force", "--sign", "-", bundle.path]
    try signer.run()
    signer.waitUntilExit()
    guard signer.terminationStatus == 0 else { throw ProbeError("Could not sign temporary app") }
    return executable
}

// 进程仅使用本次运行的临时配置和报告。
func withWindow<T>(_ executable: URL, run: (TestWindow) throws -> T) throws -> T {
    let directory = FileManager.default.temporaryDirectory
        .appendingPathComponent("zhiji-birthplace-perf-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: directory) }
    try Data().write(to: directory.appendingPathComponent("first-launch-v1.done"))
    let report = directory.appendingPathComponent("input.txt")
    let app = NativeTestApplication()
    app.executableURL = executable
    var environment = ProcessInfo.processInfo.environment
    environment["ZHIJI_CONFIG_DIR"] = directory.path
    environment["ZHIJI_INPUT_REPORT"] = report.path
    environment.removeValue(forKey: "ZHIJI_FIRST_FRAME_REPORT")
    app.environment = environment
    try app.run()
    defer {
        if app.isRunning { app.terminate(); app.waitUntilExit() }
    }
    let window = TestWindow(process: app.processIdentifier, report: report)
    try window.press("date-source-toggle")
    _ = try window.element("date-mode-solar")
    // 弹层动效完成后再开始出生地测量，首帧和取数对话框的打开均在计时之外。
    Thread.sleep(forTimeInterval: 0.35)
    return try run(window)
}

struct FrameSample {
    let submit: Double
    let update: Double
    let encode: Double

    init(_ line: Substring) throws {
        let fields = line.split(separator: " ")
        guard fields.count == 3 else { throw ProbeError("Invalid Rune input sample: \(line)") }
        func value(_ index: Int, _ prefix: String) throws -> Double {
            let field = fields[index]
            guard field.hasPrefix(prefix),
                  let value = Double(field.dropFirst(prefix.count)), value.isFinite, value >= 0
            else { throw ProbeError("Invalid Rune input sample: \(line)") }
            return value
        }
        submit = try value(0, "input_to_submit_ms=")
        update = try value(1, "update_ms=")
        encode = try value(2, "encode_ms=")
    }
}

func report(_ label: String, _ samples: [FrameSample]) {
    let percentiles = [("p50", 0.50), ("p95", 0.95)]
    let fields = [("submit", samples.map(\.submit)), ("update", samples.map(\.update)), ("encode", samples.map(\.encode))]
    let values = fields.flatMap { key, samples in
        let sorted = samples.sorted()
        return percentiles.map { name, fraction in
            let sample = sorted[Int(ceil(Double(sorted.count) * fraction)) - 1]
            return "\(key)_\(name)_ms=\(String(format: "%.3f", sample))"
        }
    }
    print(([label, "n=\(samples.count)"] + values).joined(separator: " "))
}

@main
struct BirthplacePerformance {
    static func main() {
        guard CommandLine.arguments.count == 2 else {
            fputs("usage: macos_birthplace_performance <release-perf-probe-binary>\n", stderr)
            exit(2)
        }
        guard AXIsProcessTrusted() else {
            fputs("Accessibility permission is required for the invoking terminal.\n", stderr)
            exit(77)
        }

        let binary = URL(fileURLWithPath: CommandLine.arguments[1])
        let smoke = ProcessInfo.processInfo.environment["ZHIJI_BIRTHPLACE_PERF_SMOKE"] == "1"
        let scenarios = [
            ("domestic", "birthplace-trigger", [["安", "庆"], ["安", "慶"], ["zz_no_place"]]),
            ("overseas", "birthplace-overseas", [["New", " York"], ["紐", "約"], ["zz_no_place"]]),
        ]
        do {
            let directory = FileManager.default.temporaryDirectory
                .appendingPathComponent("zhiji-birthplace-bundle-\(UUID().uuidString)", isDirectory: true)
            defer { try? FileManager.default.removeItem(at: directory) }
            let executable = try prepareBundle(binary, in: directory)
            try withWindow(executable) { window in
                for (mode, trigger, sequences) in scenarios {
                    try window.press(trigger)
                    try window.focus("birthplace-search")
                    var query = ""
                    var durations: [String: [FrameSample]] = [:]
                    for index in 0..<(smoke ? 1 : searchWarmup + searchSamples) {
                        for sequence in sequences {
                            if !query.isEmpty {
                                try window.press("birthplace-search-clear")
                                try window.requireQuery("", matches: false)
                                query = ""
                            }
                            for suffix in sequence {
                                query += suffix
                                let sample = try window.measureKey(0, text: suffix) {
                                    try window.requireQuery(query, matches: query != "zz_no_place")
                                }
                                if smoke || index >= searchWarmup { durations[query, default: []].append(sample) }
                            }
                        }
                    }
                    for (query, samples) in durations.sorted(by: { $0.key < $1.key }) {
                        report("\(mode)/\(query)", samples)
                    }
                    try window.press("birthplace-cancel")
                }
            }
        } catch {
            fputs("Birthplace performance probe failed: \(error)\n", stderr)
            exit(1)
        }
    }
}
