import AppKit
import ApplicationServices
import Foundation
import ImageIO

private struct ProbeError: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}

private enum Operation: String {
    case copy, export
}

private enum Sampling: String {
    case cold, warm
}

private func monotonicNow() -> Double { ProcessInfo.processInfo.systemUptime }

private func attribute(_ element: AXUIElement, _ attribute: String) -> CFTypeRef? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success else {
        return nil
    }
    return value
}

private func find(_ root: AXUIElement, matching matches: (AXUIElement) -> Bool) -> AXUIElement? {
    var pending = [root]
    var visited = Set<AXUIElement>()
    while let element = pending.popLast() {
        guard visited.insert(element).inserted else { continue }
        if matches(element) { return element }
        let children = attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? []
        pending.append(contentsOf: children.reversed())
    }
    return nil
}

private func element(_ root: AXUIElement, identifier: String) -> AXUIElement? {
    find(root) { attribute($0, kAXIdentifierAttribute) as? String == identifier }
}

private func wait<T>(_ message: String, until ready: () -> T?) throws -> T {
    let deadline = monotonicNow() + 8
    repeat {
        if let result = ready() { return result }
        Thread.sleep(forTimeInterval: 0.003)
    } while monotonicNow() < deadline
    throw ProbeError(message)
}

private struct Sample {
    let sheet: Double?
    let result: Double
    let feedback: Double
}

private struct Window {
    let pid: pid_t
    let directory: URL
    let pasteboard: NSPasteboard
    var app: AXUIElement { AXUIElementCreateApplication(pid) }

    // 每次实际点击都确认前台窗口和 AX 目标仍属于本次实例。
    func press(_ node: AXUIElement) throws {
        var target: pid_t = 0
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid,
              AXUIElementGetPid(node, &target) == .success, target == pid
        else { throw ProbeError("测试应用失去前台或 AX 目标改变，停止采样") }
        guard AXUIElementPerformAction(node, kAXPressAction as CFString) == .success else {
            throw ProbeError("本次测试窗口的 AXPress 失败")
        }
    }

    func feedback(_ message: String, identifier: String? = nil) -> Bool {
        let root: AXUIElement
        if let identifier {
            guard let container = element(app, identifier: identifier) else { return false }
            root = container
        } else {
            root = app
        }
        return find(root) { node in
            // 复制提示的外层只负责绘制和定位，AX 暴露的是内层 status。
            if identifier == nil, attribute(node, kAXSubroleAttribute) as? String != "AXApplicationStatus" {
                return false
            }
            return [kAXValueAttribute, kAXTitleAttribute, kAXDescriptionAttribute].contains {
                attribute(node, $0) as? String == message
            }
        } != nil
    }

    func finish(
        from started: Double,
        message: String,
        feedbackID: String? = nil,
        resultReady: () -> Bool
    ) throws -> (result: Double, feedback: Double) {
        let deadline = started + 8
        var result: Double?
        var feedbackTime: Double?
        repeat {
            if result == nil && resultReady() { result = monotonicNow() }
            if feedbackTime == nil && feedback(message, identifier: feedbackID) { feedbackTime = monotonicNow() }
            if let result, let feedbackTime {
                return ((result - started) * 1_000, (feedbackTime - started) * 1_000)
            }
            Thread.sleep(forTimeInterval: 0.003)
        } while monotonicNow() < deadline
        throw ProbeError("未观察到本次操作的结果与「\(message)」")
    }

    func copy() throws -> Sample {
        let more = try wait("找不到更多操作") { element(app, identifier: "mark-more") }
        try press(more)
        let command = try wait("复制命令未就绪") {
            feedback("已复制")
                ? nil : element(app, identifier: "mark-copy-image")
        }
        let generation = pasteboard.changeCount
        let started = monotonicNow()
        try press(command)
        let times = try finish(from: started, message: "已复制") {
            pasteboard.changeCount > generation && (pasteboard.types?.contains(.png) ?? false)
        }
        guard let data = pasteboard.data(forType: .png) else { throw ProbeError("命名板没有 PNG") }
        try checkPNG(data)
        return Sample(sheet: nil, result: times.result, feedback: times.feedback)
    }

    func export() throws -> Sample {
        let button = try wait("找不到导出按钮") { element(app, identifier: "export-image") }
        let opening = monotonicNow()
        try press(button)
        let sheet = try wait("找不到原生保存面板") {
            find(app) { attribute($0, kAXRoleAttribute) as? String == kAXSheetRole }
        }
        let opened = monotonicNow()
        let name = "chart-\(UUID().uuidString).png"
        let output = directory.appendingPathComponent(name)
        let field = try wait("找不到原生保存面板的文件名") {
            element(sheet, identifier: "saveAsNameTextField")
        }
        var target: pid_t = 0
        guard AXUIElementGetPid(field, &target) == .success, target == pid,
              AXUIElementSetAttributeValue(field, kAXValueAttribute as CFString, name as CFString) == .success
        else { throw ProbeError("无法设置本次样本的文件名") }
        let save = try wait("找不到原生保存面板的确认按钮") {
            element(sheet, identifier: "SaveButton") ?? find(sheet) { node in
                attribute(node, kAXRoleAttribute) as? String == kAXButtonRole
                    && ["存储", "儲存", "保存", "Save"].contains(attribute(node, kAXTitleAttribute) as? String ?? "")
            }
        }
        guard !feedback("已导出", identifier: "export-status") else { throw ProbeError("出现上次导出的结果") }
        let confirming = monotonicNow()
        try press(save)
        let times = try finish(from: confirming, message: "已导出", feedbackID: "export-status") {
            FileManager.default.fileExists(atPath: output.path)
        }
        try checkPNG(Data(contentsOf: output))
        try FileManager.default.removeItem(at: output)
        return Sample(sheet: (opened - opening) * 1_000, result: times.result, feedback: times.feedback)
    }
}

private func checkPNG(_ data: Data) throws {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil),
          let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
          CGImageSourceGetType(source) as String? == "public.png",
          properties[kCGImagePropertyPixelWidth] as? Int == 1_320,
          properties[kCGImagePropertyPixelHeight] as? Int == 1_320
    else { throw ProbeError("输出不是预期尺寸的 2× PNG") }
}

// 独立标识避免系统将启动请求投递给用户已安装或正在使用的知几。
private func makeBundle(_ binary: URL, in directory: URL) throws -> URL {
    let bundle = directory.appendingPathComponent("Zhiji Export Probe.app")
    let contents = bundle.appendingPathComponent("Contents")
    let executable = contents.appendingPathComponent("MacOS/zhiji")
    try FileManager.default.createDirectory(at: executable.deletingLastPathComponent(), withIntermediateDirectories: true)
    try FileManager.default.copyItem(at: binary, to: executable)
    let info = [
        "CFBundleIdentifier": "com.matharts.zhiji.export-probe.\(UUID().uuidString.lowercased())",
        "CFBundleName": "Zhiji Export Probe",
        "CFBundleExecutable": "zhiji",
        "CFBundlePackageType": "APPL",
        "CFBundleVersion": "1",
    ]
    try PropertyListSerialization.data(fromPropertyList: info, format: .xml, options: 0)
        .write(to: contents.appendingPathComponent("Info.plist"))
    let signer = Process()
    signer.executableURL = URL(fileURLWithPath: "/usr/bin/codesign")
    signer.arguments = ["--force", "--sign", "-", bundle.path]
    try signer.run()
    signer.waitUntilExit()
    guard signer.terminationStatus == 0 else { throw ProbeError("临时应用签名失败") }
    return executable
}

private func withWindow<T>(_ executable: URL, run: (Window) throws -> T) throws -> T {
    let token = UUID().uuidString.lowercased()
    let config = FileManager.default.temporaryDirectory.appendingPathComponent("zhiji-native-export-\(token)")
    let output = config.appendingPathComponent("exports")
    let manager = FileManager.default
    try manager.createDirectory(at: config, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
    defer { try? manager.removeItem(at: config) }
    try manager.createDirectory(at: output, withIntermediateDirectories: false)
    try Data().write(to: config.appendingPathComponent("first-launch-v1.done"))
    let expected = "org.matharts.zhiji.export-probe.\(token)"
    let board = NSPasteboard(name: NSPasteboard.Name(rawValue: expected))
    defer { board.releaseGlobally() }

    let app = NativeTestApplication()
    app.executableURL = executable
    app.arguments = ["--scene", "reference"]
    var environment = [
        "ZHIJI_CONFIG_DIR": config.path,
        "ZHIJI_NATIVE_EXPORT_PROBE": "1",
        "RUNE_GPU_BACKEND": "wgpu",
    ]
    environment["WGPU_ADAPTER_NAME"] = ProcessInfo.processInfo.environment["WGPU_ADAPTER_NAME"]
    app.environment = environment
    try app.run()
    defer {
        if app.isRunning { app.terminate(); app.waitUntilExit() }
        app.cleanup()
    }
    let root = AXUIElementCreateApplication(app.processIdentifier)
    let marker = config.appendingPathComponent("pasteboard.ready")
    _ = try wait("系统剪贴板隔离未确认") {
        (try? String(contentsOf: marker, encoding: .utf8)) == expected ? true : nil
    }
    _ = try wait("固定命盘窗口未就绪") { element(root, identifier: "export-image") }
    // 首次绘制和切入场景产生的动画留在操作计时之外。
    Thread.sleep(forTimeInterval: 0.35)
    return try run(Window(pid: app.processIdentifier, directory: output, pasteboard: board))
}

private func report(_ label: String, _ samples: [Sample]) {
    func metrics(_ name: String, _ values: [Double]) -> [String] {
        guard !values.isEmpty else { return [] }
        if values.count == 1 { return ["\(name)_ms=\(String(format: "%.3f", values[0]))"] }
        let sorted = values.sorted()
        return [("p50", 0.5), ("p95", 0.95)].map { percentile, fraction in
            let value = sorted[Int(ceil(Double(sorted.count) * fraction)) - 1]
            return "\(name)_\(percentile)_ms=\(String(format: "%.3f", value))"
        }
    }
    let values = metrics("panel", samples.compactMap(\.sheet))
        + metrics("result", samples.map(\.result)) + metrics("feedback", samples.map(\.feedback))
    print(([label, "n=\(samples.count)"] + values).joined(separator: " "))
}

private func sample(_ label: String, count: Int, measure: () throws -> Sample) throws {
    var samples: [Sample] = []
    defer {
        if !samples.isEmpty { report(label, samples) }
    }
    for _ in 0..<count { samples.append(try measure()) }
}

@main
struct NativeExportPerformance {
    static func main() {
        let args = CommandLine.arguments
        guard args.count == 5, let operation = Operation(rawValue: args[2]),
              let sampling = Sampling(rawValue: args[3]), let count = Int(args[4]), count > 0
        else {
            fputs("usage: macos_export_performance <release-perf-probe-binary> <copy|export> <cold|warm> <samples>\n", stderr)
            exit(2)
        }
        guard AXIsProcessTrusted() else {
            fputs("需要终端已有辅助功能权限\n", stderr)
            exit(77)
        }
        do {
            let manager = FileManager.default
            let directory = manager.temporaryDirectory.appendingPathComponent("zhiji-export-bundle-\(UUID().uuidString)")
            try manager.createDirectory(at: directory, withIntermediateDirectories: false)
            defer { try? manager.removeItem(at: directory) }
            let executable = try makeBundle(URL(fileURLWithPath: args[1]), in: directory)
            let measure: (Window) throws -> Sample = { window in
                switch operation {
                case .copy: try window.copy()
                case .export: try window.export()
                }
            }
            if sampling == .cold {
                try sample("\(operation.rawValue)_fresh_process", count: count) {
                    try withWindow(executable, run: measure)
                }
            } else {
                try withWindow(executable) { window in
                    report("\(operation.rawValue)_first", [try measure(window)])
                    for _ in 0..<3 { _ = try measure(window) }
                    try sample("\(operation.rawValue)_repeat", count: count) { try measure(window) }
                }
            }
        } catch {
            fputs("原生导出测量失败：\(error)\n", stderr)
            exit(1)
        }
    }
}
