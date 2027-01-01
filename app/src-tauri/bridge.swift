import AppKit
import LocalAuthentication
import NetworkExtension
import ServiceManagement
import SystemExtensions
import UserNotifications

// Everything that only Apple's Swift frameworks offer. Rust calls `gs_bridge` and gets exactly one answer per call.

public typealias Reply = @convention(c) (UInt64, Bool, UnsafePointer<CChar>) -> Void
public typealias Chosen = @convention(c) (UnsafePointer<CChar>) -> Void
private let extensionID = "com.mikepenz.guardianshield.network"

private struct Call {
    let id: UInt64, reply: Reply
    func callAsFunction(_ ok: Bool, _ text: String = "") { text.withCString { reply(id, ok, $0) } }
}

@_cdecl("gs_bridge") public func bridge(_ command: UnsafePointer<CChar>, _ argument: UnsafePointer<CChar>, _ id: UInt64, _ reply: @escaping Reply) {
    let command = String(cString: command), argument = String(cString: argument), call = Call(id: id, reply: reply)
    DispatchQueue.main.async {
        switch command {
        case "confirm": confirm(argument, .deviceOwnerAuthentication, call)
        case "fingerprint": confirm(argument, .deviceOwnerAuthenticationWithBiometrics, call)
        case "pin": askPin(argument, new: false, call)
        case "new-pin": askPin(argument, new: true, call)
        case "has-fingerprint": call(LAContext().canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil))
        case "extension-version": version(call)
        case "activate": Request.submit(.activationRequest(forExtensionWithIdentifier: extensionID, queue: .main), call)
        case "start": start(call)
        case "stop": stop(call)
        case "extension": status(call)
        case "remove-extension": removeExtension(call)
        case "trash-app": NSWorkspace.shared.recycle([Bundle.main.bundleURL]) { _, error in call(error == nil, error?.localizedDescription ?? "") }
        case "notify": notify(argument, call)
        case "can-tell": canTell(call)
        case "notification-permission": permission(call)
        case "allow-notifications": allowNotifications(call)
        case "open": call(URL(string: argument).map(NSWorkspace.shared.open) ?? false)
        case "login": login(argument, call)
        case "choose-folder": chooseFolder(call)
        // Shows what is in the folder. Opening it instead would start a folder that is an app.
        case "show-folder": call(NSWorkspace.shared.selectFile(nil, inFileViewerRootedAtPath: argument), "the folder is not there")
        case "code": code(argument, call)
        case "dock-icon": dockIcon(call)
        default: call(false, "unknown command")
        }
    }
}

// MARK: Icon in the Dock

private var watchesTheme = false

/// macOS picks the dark icon only if "Icon & widget style" says so, not with the dark look. While the app runs, it can do so itself.
private func dockIcon(_ call: Call) {
    let update = {
        let dark = UserDefaults.standard.string(forKey: "AppleInterfaceStyle") == "Dark", chosen = UserDefaults.standard.string(forKey: "AppleIconAppearanceTheme") != nil
        NSApp.applicationIconImage = dark && !chosen ? Bundle.main.image(forResource: "dock-dark") : nil
    }
    if !watchesTheme {
        watchesTheme = true
        DistributedNotificationCenter.default().addObserver(forName: Notification.Name("AppleInterfaceThemeChangedNotification"), object: nil, queue: .main) { _ in update() }
    }
    update()
    call(true)
}

// MARK: Signed programs

/// Which code a program is. It stays the same when the same code is signed again, unlike the file.
private func code(_ path: String, _ call: Call) {
    var program: SecStaticCode?, info: CFDictionary?
    guard SecStaticCodeCreateWithPath(URL(fileURLWithPath: path) as CFURL, [], &program) == errSecSuccess, let program,
          SecStaticCodeCheckValidity(program, [], nil) == errSecSuccess,
          SecCodeCopySigningInformation(program, [], &info) == errSecSuccess,
          let hash = (info as? [String: Any])?[kSecCodeInfoUnique as String] as? Data else { return call(false, "not signed") }
    call(true, hash.base64EncodedString())
}

// MARK: Touch ID, or the password of the Mac

/// With a fingerprint, the answer says which set of fingerprints this Mac knows. It changes when one is added.
private func confirm(_ reason: String, _ policy: LAPolicy, _ call: Call) {
    let context = LAContext(), finger = policy == .deviceOwnerAuthenticationWithBiometrics
    // No button for the password.
    if finger { context.localizedFallbackTitle = "" }
    context.evaluatePolicy(policy, localizedReason: reason) { ok, error in
        if ok { return call(true, finger ? context.domainState.biometry.stateHash?.base64EncodedString() ?? "" : "") }
        switch (error as? LAError)?.code {
        case .userCancel, .appCancel, .systemCancel: call(false, "cancelled")
        case .biometryLockout: call(false, "Too many attempts. Lock the screen, unlock it with your password, then try again")
        case .biometryNotAvailable, .biometryNotEnrolled: call(false, "no-fingerprint")
        default: call(false, error?.localizedDescription ?? "not confirmed")
        }
    }
}

/// A window of macOS and not a page, so nothing that runs in a page ever sees the PIN.
private func askPin(_ text: String, new: Bool, _ call: Call) {
    // Not from the queue itself, which would stand still as long as the window is open.
    RunLoop.main.perform {
        let alert = NSAlert(), fields = new ? ["New PIN", "The same PIN again"] : ["PIN"]
        (alert.messageText, alert.informativeText) = (new ? "Choose a PIN" : "Enter your Guardian Shield PIN", text)
        alert.addButton(withTitle: new ? "Set PIN" : "Confirm")
        alert.addButton(withTitle: "Cancel")
        let inputs = fields.enumerated().map { i, name in
            let field = NSSecureTextField(frame: NSRect(x: 0, y: (fields.count - 1 - i) * 32, width: 230, height: 24))
            field.placeholderString = name
            field.setAccessibilityLabel(name)
            return field
        }
        let box = NSView(frame: NSRect(x: 0, y: 0, width: 230, height: fields.count * 32 - 8))
        inputs.forEach(box.addSubview)
        if new { inputs[0].nextKeyView = inputs[1] }
        alert.accessoryView = box
        alert.window.initialFirstResponder = inputs[0]
        alert.window.level = .modalPanel
        NSApp.activate(ignoringOtherApps: true)
        guard alert.runModal() == .alertFirstButtonReturn else { return call(false, "cancelled") }
        guard Set(inputs.map(\.stringValue)).count == 1 else { return call(false, "pins-differ") }
        call(true, inputs[0].stringValue)
    }
}

// MARK: Network extension

private final class Request: NSObject, OSSystemExtensionRequestDelegate {
    /// macOS does not keep them alive.
    private static var running: [Request] = []
    private var call: Call?
    private var goneIsFine = false
    static func submit(_ request: OSSystemExtensionRequest, _ call: Call, goneIsFine: Bool = false) {
        let me = Request()
        me.call = call
        me.goneIsFine = goneIsFine
        running.append(me)
        request.delegate = me
        OSSystemExtensionManager.shared.submitRequest(request)
    }
    private func finish(_ ok: Bool, _ text: String = "") {
        call?(ok, text)
        call = nil
        Self.running.removeAll { $0 === self }
    }
    /// Whether the version that runs is the one in this app.
    func request(_ r: OSSystemExtensionRequest, foundProperties found: [OSSystemExtensionProperties]) {
        let ours = Bundle(url: Bundle.main.bundleURL.appendingPathComponent("Contents/Library/SystemExtensions/\(extensionID).systemextension"))
        let version = ours?.object(forInfoDictionaryKey: "CFBundleVersion") as? String
        let active = found.first { $0.isEnabled && !$0.isUninstalling }
        finish(true, active == nil || version == nil ? "" : active!.bundleVersion == version ? "current" : "old")
    }
    func request(_ r: OSSystemExtensionRequest, actionForReplacingExtension old: OSSystemExtensionProperties,
                 withExtension new: OSSystemExtensionProperties) -> OSSystemExtensionRequest.ReplacementAction { .replace }
    func requestNeedsUserApproval(_ r: OSSystemExtensionRequest) { finish(false, "needs-approval") }
    func request(_ r: OSSystemExtensionRequest, didFinishWithResult result: OSSystemExtensionRequest.Result) {
        finish(result == .completed, result == .completed ? "" : "needs-restart")
    }
    func request(_ r: OSSystemExtensionRequest, didFailWithError error: Error) {
        // Nothing to remove if it was never allowed.
        finish(goneIsFine && (error as? OSSystemExtensionError)?.code == .extensionNotFound, error.localizedDescription)
    }
}

private func version(_ call: Call) { Request.submit(.propertiesRequest(forExtensionWithIdentifier: extensionID, queue: .main), call) }

private func manager(_ call: Call, _ body: @escaping (NETransparentProxyManager?) -> Void) {
    NETransparentProxyManager.loadAllFromPreferences { list, error in
        if let error { return call(false, error.localizedDescription) }
        body(list?.first as? NETransparentProxyManager)
    }
}

private func start(_ call: Call) {
    manager(call) { existing in
        let m = existing ?? NETransparentProxyManager()
        let config = NETunnelProviderProtocol()
        config.providerBundleIdentifier = extensionID
        config.serverAddress = "Guardian Shield"
        m.protocolConfiguration = config
        m.localizedDescription = "Guardian Shield"
        m.isEnabled = true
        // Otherwise it stays off after a crash, and nothing is checked until somebody notices.
        m.onDemandRules = [NEOnDemandRuleConnect()]
        m.isOnDemandEnabled = true
        m.saveToPreferences { error in
            if let error { return call(false, error.localizedDescription) }
            m.loadFromPreferences { error in
                if let error { return call(false, error.localizedDescription) }
                do { try m.connection.startVPNTunnel() } catch { return call(false, error.localizedDescription) }
                wait(m, .connected, call)
            }
        }
    }
}

private func stop(_ call: Call) {
    manager(call) { m in
        guard let m else { return call(true) }
        let end = {
            guard m.connection.status != .disconnected, m.connection.status != .invalid else { return call(true) }
            m.connection.stopVPNTunnel()
            wait(m, .disconnected, call)
        }
        guard m.isOnDemandEnabled else { return end() }
        // First, or macOS starts it again at once.
        m.isOnDemandEnabled = false
        m.saveToPreferences { error in
            if let error { return call(false, error.localizedDescription) }
            end()
        }
    }
}

/// Its settings in macOS first. Without them it does not run, even if macOS keeps it until the next restart.
private func removeExtension(_ call: Call) {
    manager(call) { m in
        let deactivate = { Request.submit(.deactivationRequest(forExtensionWithIdentifier: extensionID, queue: .main), call, goneIsFine: true) }
        guard let m else { return deactivate() }
        m.removeFromPreferences { error in
            if let error { return call(false, error.localizedDescription) }
            deactivate()
        }
    }
}

private func wait(_ m: NETransparentProxyManager, _ wanted: NEVPNStatus, _ call: Call, _ tries: Int = 60) {
    if m.connection.status == wanted { return call(true) }
    if tries == 0 { return call(false, "the network extension did not answer") }
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { wait(m, wanted, call, tries - 1) }
}

private func status(_ call: Call) {
    manager(call) { m in call(true, m == nil ? "missing" : m!.connection.status == .connected ? "on" : "off") }
}

// MARK: Folders

private func chooseFolder(_ call: Call) {
    let panel = NSOpenPanel()
    (panel.canChooseFiles, panel.canChooseDirectories, panel.prompt) = (false, true, "Choose")
    panel.begin { call(true, $0 == .OK ? panel.url?.path ?? "" : "") }
}

// MARK: Which app is in front

private var front: NSRunningApplication?

@_cdecl("gs_keep_front") public func keepFront() {
    front = NSApp.isActive ? nil : NSWorkspace.shared.frontmostApplication
}

@_cdecl("gs_give_front_back") public func giveFrontBack() {
    guard let other = front, !other.isTerminated, NSApp.isActive else { return }
    front = nil
    NSApp.yieldActivation(to: other)
    other.activate()
}

// MARK: Start with the Mac

@_cdecl("gs_opened_at_login") public func openedAtLogin() -> Bool {
    let event = NSAppleEventManager.shared().currentAppleEvent
    return event?.eventID == kAEOpenApplication && event?.paramDescriptor(forKeyword: keyAEPropData)?.enumCodeValue == keyAELaunchedAsLogInItem
}

private func login(_ argument: String, _ call: Call) {
    do {
        if argument == "on" { try SMAppService.mainApp.register() }
        // macOS refuses to take out an app that is not on the list.
        if argument == "off", [.enabled, .requiresApproval].contains(SMAppService.mainApp.status) { try SMAppService.mainApp.unregister() }
        call(true, SMAppService.mainApp.status == .enabled ? "on" : "off")
    } catch { call(false, error.localizedDescription) }
}

// MARK: Notifications

private final class Notifications: NSObject, UNUserNotificationCenterDelegate {
    static let shared = Notifications()
    var chosen: Chosen?
    /// Reports the button that was pressed, together with what the notification was about.
    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse, withCompletionHandler done: @escaping () -> Void) {
        let about = response.notification.request.content.userInfo["about"] as? String ?? "{}"
        let action = response.actionIdentifier == UNNotificationDefaultActionIdentifier ? "open" : response.actionIdentifier
        if response.actionIdentifier != UNNotificationDismissActionIdentifier { "\(action) \(about)".withCString { chosen?($0) } }
        done()
    }
    func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent n: UNNotification, withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void) {
        done([.banner, .list, .sound])
    }
}

@_cdecl("gs_notifications") public func notifications(_ chosen: @escaping Chosen) {
    let center = UNUserNotificationCenter.current()
    Notifications.shared.chosen = chosen
    center.delegate = Notifications.shared
    center.setNotificationCategories([
        UNNotificationCategory(identifier: "waiting", actions: [
            UNNotificationAction(identifier: "allow", title: "Allow this version"),
            UNNotificationAction(identifier: "wait", title: "Keep waiting"),
        ], intentIdentifiers: []),
        UNNotificationCategory(identifier: "bad", actions: [UNNotificationAction(identifier: "open", title: "See what to do", options: .foreground)], intentIdentifiers: []),
    ])
}

/// Whether a notification would be seen now. Asking for the permission shows a question only the first time.
private func canTell(_ call: Call) {
    let center = UNUserNotificationCenter.current()
    center.requestAuthorization(options: [.alert, .sound]) { _, _ in
        center.getNotificationSettings { settings in
            let locked = (CGSessionCopyCurrentDictionary() as? [String: Any])?["CGSSessionScreenIsLocked"] as? Bool ?? false
            let seen = settings.authorizationStatus == .authorized && settings.alertStyle != .none && !locked
            call(true, seen ? "on" : "off")
        }
    }
}

/// `ask` while the person has not been asked, `silent` while notifications only go to the list. Shows no question.
private func permission(_ call: Call) {
    UNUserNotificationCenter.current().getNotificationSettings { settings in
        switch settings.authorizationStatus {
        case .notDetermined: call(true, "ask")
        case .denied: call(true, "denied")
        default: call(true, settings.alertStyle == .none ? "silent" : "allowed")
        }
    }
}

private func allowNotifications(_ call: Call) {
    let center = UNUserNotificationCenter.current()
    center.getNotificationSettings { settings in
        if settings.authorizationStatus == .notDetermined {
            center.requestAuthorization(options: [.alert, .sound]) { _, _ in permission(call) }
            return
        }
        // macOS asks only once. After that, only its settings change the answer.
        let page = "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id=\(Bundle.main.bundleIdentifier ?? "")"
        if let url = URL(string: page) { DispatchQueue.main.async { NSWorkspace.shared.open(url) } }
        permission(call)
    }
}

/// Takes `id`, `title`, `body`, `kind` and `about`. The same id replaces an earlier notification.
private func notify(_ json: String, _ call: Call) {
    guard let n = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: String] else { return call(false, "unreadable") }
    let center = UNUserNotificationCenter.current()
    center.requestAuthorization(options: [.alert, .sound]) { allowed, _ in
        guard allowed else { return call(false, "not allowed") }
        let content = UNMutableNotificationContent()
        content.title = n["title"] ?? ""
        content.body = n["body"] ?? ""
        content.categoryIdentifier = n["kind"] ?? ""
        content.userInfo = ["about": n["about"] ?? "{}"]
        if n["kind"] == "bad" || n["sound"] != nil { content.sound = .default }
        center.add(UNNotificationRequest(identifier: n["id"] ?? UUID().uuidString, content: content, trigger: nil)) { call($0 == nil, $0?.localizedDescription ?? "") }
    }
}
