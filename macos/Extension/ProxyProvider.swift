import Darwin
import Network
import NetworkExtension
import Security
import os

/// Hands connections to registries to the daemon. It holds no policy, and macOS never shows it any other traffic.
final class ProxyProvider: NETransparentProxyProvider {
    private let log = Logger(subsystem: "com.mikepenz.guardianshield", category: "flow")
    private let queue = DispatchQueue(label: "guardian.flows", attributes: .concurrent)
    /// The daemon's process, once its signature was checked.
    private let daemon = OSAllocatedUnfairLock<Data?>(initialState: nil)

    override func startProxy(options: [String: Any]?, completionHandler: @escaping (Error?) -> Void) {
        let settings = NETransparentProxyNetworkSettings(tunnelRemoteAddress: "127.0.0.1")
        settings.includedNetworkRules = Registries.hosts.map {
            NENetworkRule(destinationHostEndpoint: .hostPort(host: .init($0), port: 443), protocol: .TCP)
        }
        log.notice("start")
        setTunnelNetworkSettings(settings) { completionHandler($0) }
    }

    override func stopProxy(with reason: NEProviderStopReason, completionHandler: @escaping () -> Void) {
        log.notice("stop reason=\(reason.rawValue)")
        completionHandler()
    }

    override func sleep(completionHandler: @escaping () -> Void) { log.notice("sleep"); completionHandler() }
    override func wake() { log.notice("wake") }

    override func handleNewFlow(_ flow: NEAppProxyFlow) -> Bool {
        guard let tcp = flow as? NEAppProxyTCPFlow,
              case let .hostPort(host, port) = tcp.remoteFlowEndpoint, port == 443 else { return false }
        // Our own upstream connections must not come back to us.
        if isDaemon(flow.metaData) { return false }
        let pid = flow.metaData.sourceAppAuditToken.map(Self.pid) ?? -1
        let preface: [String: Any] = ["address": Self.text(host), "pid": Int(pid)]
        relay(tcp, preface: preface)
        return true
    }

    /// Any program can call itself like the daemon, so the name alone does not count. The signature has to be ours.
    private func isDaemon(_ source: NEFlowMetaData) -> Bool {
        guard source.sourceAppSigningIdentifier.hasSuffix(Registries.daemonIdentifier),
              let token = source.sourceAppAuditToken else { return false }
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
