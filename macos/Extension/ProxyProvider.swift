import Darwin
import Network
import NetworkExtension
import Security
import os

/// Hands connections to registries to the daemon. It holds no policy, and macOS never shows it any other traffic.
/// The daemon says which servers those are, so a person can add some.
final class ProxyProvider: NETransparentProxyProvider {
    private let log = Logger(subsystem: "com.mikepenz.guardianshield", category: "flow")
    private let queue = DispatchQueue(label: "guardian.flows", attributes: .concurrent)
    /// The daemon's process, once its signature was checked.
    private let daemon = OSAllocatedUnfairLock<Data?>(initialState: nil)

    private lazy var places = Places(queue: queue) { [weak self] in self?.apply($0) { _ in } }

    override func startProxy(options: [String: Any]?, completionHandler: @escaping (Error?) -> Void) {
        log.notice("start")
        apply(places.last) { [places] error in
            completionHandler(error)
            if error == nil { places.follow() }
        }
    }

    private func apply(_ places: Set<Place>, _ done: @escaping (Error?) -> Void) {
        let settings = NETransparentProxyNetworkSettings(tunnelRemoteAddress: "127.0.0.1")
        // UDP as well, since HTTP/3 would lead past us. It is only ever refused.
        settings.includedNetworkRules = places.flatMap { place in
            [false, true].compactMap { udp -> NENetworkRule? in
                guard let port = NWEndpoint.Port(rawValue: place.port) else { return nil }
                let to = NWEndpoint.hostPort(host: .init(place.host), port: port)
                // A server without a name is a network with one address.
                if IPv4Address(place.host) != nil { return NENetworkRule(destinationNetworkEndpoint: to, prefix: 32, protocol: udp ? .UDP : .TCP) }
                if IPv6Address(place.host) != nil { return NENetworkRule(destinationNetworkEndpoint: to, prefix: 128, protocol: udp ? .UDP : .TCP) }
                return NENetworkRule(destinationHostEndpoint: to, protocol: udp ? .UDP : .TCP)
            }
        }
        setTunnelNetworkSettings(settings) { [log] error in
            log.notice("places=\(places.count) error=\(error?.localizedDescription ?? "none", privacy: .public)")
            done(error)
        }
    }

    override func stopProxy(with reason: NEProviderStopReason, completionHandler: @escaping () -> Void) {
        log.notice("stop reason=\(reason.rawValue)")
        places.stop()
        completionHandler()
    }

    override func sleep(completionHandler: @escaping () -> Void) { log.notice("sleep"); completionHandler() }
    override func wake() { log.notice("wake") }

    override func handleNewFlow(_ flow: NEAppProxyFlow) -> Bool {
        if flow is NEAppProxyUDPFlow {
            // Programs that try HTTP/3 go on with TCP then.
            let refused = NSError(domain: NEAppProxyErrorDomain, code: NEAppProxyFlowError.refused.rawValue)
            flow.closeReadWithError(refused)
            flow.closeWriteWithError(refused)
            return true
        }
        guard let tcp = flow as? NEAppProxyTCPFlow,
              case let .hostPort(host, port) = tcp.remoteFlowEndpoint else { return false }
        // Our own upstream connections must not come back to us.
        if isDaemon(flow.metaData) { return false }
        let token = flow.metaData.sourceAppAuditToken
        // The token names the program itself. The number alone could belong to another one a moment later.
        let preface: [String: Any] = ["address": Self.text(host), "port": Int(port.rawValue), "pid": Int(token.map(Self.pid) ?? -1),
                                      "token": token?.map { String(format: "%02x", $0) }.joined() ?? ""]
        relay(tcp, preface: preface)
        return true
    }

    /// Any program can call itself like the daemon, so the name alone does not count. The signature has to be ours. Anyone can also start
    /// the daemon again, as a way around the checks, so only the one that runs as root counts.
    private func isDaemon(_ source: NEFlowMetaData) -> Bool {
        guard source.sourceAppSigningIdentifier.hasSuffix(Registries.daemonIdentifier),
              let token = source.sourceAppAuditToken, Self.isRoot(token) else { return false }
        if daemon.withLock({ $0 == token }) { return true }
        let rule = "anchor apple generic and identifier \"\(Registries.daemonIdentifier)\" and certificate leaf[subject.OU] = \"\(Registries.team)\""
        var code: SecCode?
        var requirement: SecRequirement?
        guard SecCodeCopyGuestWithAttributes(nil, [kSecGuestAttributeAudit: token] as CFDictionary, [], &code) == errSecSuccess, let code,
              SecRequirementCreateWithString(rule as CFString, [], &requirement) == errSecSuccess,
              SecCodeCheckValidity(code, [], requirement) == errSecSuccess else {
            log.error("a program imitates the daemon")
            return false
        }
        daemon.withLock { $0 = token }
        return true
    }

    private func relay(_ flow: NEAppProxyTCPFlow, preface: [String: Any]) {
        let link = NWConnection(to: .unix(path: Registries.socketPath), using: .tcp)
        var opened = false
        link.stateUpdateHandler = { [log] state in
            switch state {
            case .ready where !opened:
                opened = true
                var line = (try? JSONSerialization.data(withJSONObject: preface, options: [.sortedKeys])) ?? Data()
                line.append(0x0A)
                link.send(content: line, completion: .contentProcessed { _ in })
                flow.open(withLocalFlowEndpoint: nil) { error in
                    if let error { Self.close(flow, link, error); return }
                    self.upload(flow, link)
                    self.download(flow, link)
                }
            case .waiting(let error), .failed(let error):
                // Daemon unreachable: refuse this registry connection.
                log.error("daemon unreachable: \(error.localizedDescription, privacy: .public)")
                Self.close(flow, link, NSError(domain: NEAppProxyErrorDomain, code: NEAppProxyFlowError.refused.rawValue))
            default: break
            }
        }
        link.start(queue: queue)
    }

    private func upload(_ flow: NEAppProxyTCPFlow, _ link: NWConnection) {
        flow.readData { data, error in
            guard error == nil, let data, !data.isEmpty else {
                link.send(content: nil, contentContext: .finalMessage, isComplete: true, completion: .contentProcessed { _ in })
                return
            }
            link.send(content: data, completion: .contentProcessed { failure in
                if let failure { Self.close(flow, link, failure) } else { self.upload(flow, link) }
            })
        }
    }

    private func download(_ flow: NEAppProxyTCPFlow, _ link: NWConnection) {
        link.receive(minimumIncompleteLength: 1, maximumLength: 65_536) { data, _, done, error in
            let finish = { if done || error != nil { Self.close(flow, link, error) } else { self.download(flow, link) } }
            guard let data, !data.isEmpty else { finish(); return }
            flow.write(data) { failure in
                if let failure { Self.close(flow, link, failure) } else { finish() }
            }
        }
    }

    private static func close(_ flow: NEAppProxyTCPFlow, _ link: NWConnection, _ error: Error?) {
        flow.closeReadWithError(error)
        flow.closeWriteWithError(error)
        link.stateUpdateHandler = nil
        link.cancel()
    }

    private static func isRoot(_ token: Data) -> Bool {
        guard token.count == MemoryLayout<audit_token_t>.size else { return false }
        return audit_token_to_euid(token.withUnsafeBytes { $0.loadUnaligned(as: audit_token_t.self) }) == 0
    }

    private static func pid(_ token: Data) -> pid_t {
        guard token.count == MemoryLayout<audit_token_t>.size else { return -1 }
        return audit_token_to_pid(token.withUnsafeBytes { $0.loadUnaligned(as: audit_token_t.self) })
    }

    private static func text(_ host: Network.NWEndpoint.Host) -> String {
        switch host {
        case .ipv4(let a): return "\(a)".components(separatedBy: "%")[0]
        case .ipv6(let a): return "\(a)".components(separatedBy: "%")[0]
        case .name(let n, _): return n
        @unknown default: return ""
        }
    }
}
