import AppKit
import NetworkExtension
import SystemExtensions

/// Test host until the app exists: a command per launch, so each step can be tested on its own.
/// Usage: activate | start | stop | status | remove | deactivate
let extensionID = "com.mikepenz.guardianshield.network"
let arguments = Array(CommandLine.arguments.dropFirst())

func say(_ text: String) { print(text); fflush(stdout) }
func end(_ text: String, _ code: Int32 = 0) -> Never { say(text); exit(code) }

final class Request: NSObject, OSSystemExtensionRequestDelegate {
    func request(_ r: OSSystemExtensionRequest, actionForReplacingExtension old: OSSystemExtensionProperties,
                 withExtension new: OSSystemExtensionProperties) -> OSSystemExtensionRequest.ReplacementAction { .replace }
    func requestNeedsUserApproval(_ r: OSSystemExtensionRequest) { say("needs-approval") }
    func request(_ r: OSSystemExtensionRequest, didFinishWithResult result: OSSystemExtensionRequest.Result) {
        end(result == .completed ? "done" : "done-after-restart")
    }
    func request(_ r: OSSystemExtensionRequest, didFailWithError error: Error) {
        let e = error as NSError
        end("failed \(e.domain) \(e.code) \(e.localizedDescription)", 1)
    }
}
let delegate = Request()

func submit(_ request: OSSystemExtensionRequest) {
    request.delegate = delegate
    OSSystemExtensionManager.shared.submitRequest(request)
}

func manager(_ body: @escaping (NETransparentProxyManager?) -> Void) {
    NETransparentProxyManager.loadAllFromPreferences { list, error in
        if let error { end("load failed \(error)", 1) }
        body(list?.first as? NETransparentProxyManager)
    }
}

func start() {
    manager { existing in
        let m = existing ?? NETransparentProxyManager()
        let config = NETunnelProviderProtocol()
        config.providerBundleIdentifier = extensionID
        config.serverAddress = "Guardian Shield"
        m.protocolConfiguration = config
        m.localizedDescription = "Guardian Shield"
        m.isEnabled = true
        m.saveToPreferences { error in
            if let error { end("save failed \(error)", 1) }
            m.loadFromPreferences { error in
                if let error { end("reload failed \(error)", 1) }
                do { try m.connection.startVPNTunnel() } catch { end("start failed \(error)", 1) }
                waitFor(m, .connected, "connected")
            }
        }
    }
}

func waitFor(_ m: NETransparentProxyManager, _ wanted: NEVPNStatus, _ name: String, _ tries: Int = 60) {
    if m.connection.status == wanted { end(name) }
    if tries == 0 { end("timeout, status \(m.connection.status.rawValue)", 1) }
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { waitFor(m, wanted, name, tries - 1) }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
DispatchQueue.main.async {
    switch arguments.first {
    case "activate": submit(.activationRequest(forExtensionWithIdentifier: extensionID, queue: .main))
    case "deactivate": submit(.deactivationRequest(forExtensionWithIdentifier: extensionID, queue: .main))
    case "start": start()
    case "stop": manager { m in
        guard let m else { end("not configured") }
        m.connection.stopVPNTunnel(); waitFor(m, .disconnected, "disconnected")
    }
    case "remove": manager { m in
        guard let m else { end("not configured") }
        m.removeFromPreferences { end($0.map { "failed \($0)" } ?? "removed") }
    }
    case "status": manager { m in end(m.map { "status \($0.connection.status.rawValue)" } ?? "not configured") }
    default: end("usage: activate | start | stop | status | remove | deactivate", 2)
    }
}
app.run()
