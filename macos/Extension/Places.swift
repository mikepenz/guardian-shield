import Foundation
import Network

/// A server that connections are handed over for.
struct Place: Hashable, Codable {
    let host: String
    let port: UInt16

    init(host: String, port: UInt16) {
        self.host = host
        self.port = port
    }
    /// The daemon writes `["host", 443]`.
    init(from decoder: Decoder) throws {
        var list = try decoder.unkeyedContainer()
        host = try list.decode(String.self)
        port = try list.decode(UInt16.self)
    }
    func encode(to encoder: Encoder) throws {
        var list = encoder.unkeyedContainer()
        try list.encode(host)
        try list.encode(port)
    }
}

/// Asks the daemon which servers matter, and hears about every change. The last answer is kept, so that connections to
/// servers that a person added are refused, and not passed on unchecked, while the daemon is not there.
final class Places {
    private struct Answer: Codable { let places: Set<Place> }
    private static let key = "places"
    /// The ones that are always there, whatever the daemon says.
    private static let fixed = Set(Registries.hosts.map { Place(host: $0, port: 443) })

    private let queue: DispatchQueue
    private let changed: (Set<Place>) -> Void
    private var link: NWConnection?
    private var wait = 1.0
    private(set) var last: Set<Place>

    init(queue: DispatchQueue, changed: @escaping (Set<Place>) -> Void) {
        // One after the other, since the answers change what is kept here.
        self.queue = DispatchQueue(label: "guardian.places", target: queue)
        self.changed = changed
        let kept = UserDefaults.standard.data(forKey: Self.key).flatMap { try? JSONDecoder().decode(Answer.self, from: $0) }
        last = Self.fixed.union(kept?.places ?? [])
    }

    func follow() { queue.async { self.connect() } }

    func stop() {
        queue.async {
            self.link?.stateUpdateHandler = nil
            self.link?.cancel()
            self.link = nil
        }
    }

    private func connect() {
        let link = NWConnection(to: .unix(path: Registries.socketPath), using: .tcp)
        self.link = link
        link.stateUpdateHandler = { [weak self] state in
            switch state {
            case .ready:
                link.send(content: Data("{\"watch\":true}\n".utf8), completion: .contentProcessed { _ in })
                self?.read(link, Data())
            case .waiting, .failed: self?.again(link)
            default: break
            }
        }
        link.start(queue: queue)
    }

    /// Later each time, since a daemon from before this question never answers it.
    private func again(_ link: NWConnection) {
        guard self.link === link else { return }
        link.stateUpdateHandler = nil
        link.cancel()
        self.link = nil
        queue.asyncAfter(deadline: .now() + wait) { [weak self] in
            guard let self, self.link == nil else { return }
            self.connect()
        }
        wait = min(wait * 2, 60)
    }

    private func read(_ link: NWConnection, _ before: Data) {
        link.receive(minimumIncompleteLength: 1, maximumLength: 1 << 20) { [weak self] data, _, done, error in
            guard let self, self.link === link else { return }
            var buffer = before + (data ?? Data())
            while let end = buffer.firstIndex(of: 0x0A) {
                self.take(buffer[buffer.startIndex..<end])
                buffer = Data(buffer[buffer.index(after: end)...])
            }
            if done || error != nil || buffer.count > 1 << 22 { self.again(link) } else { self.read(link, buffer) }
        }
    }

    private func take(_ line: Data) {
        guard let answer = try? JSONDecoder().decode(Answer.self, from: line) else { return }
        wait = 1
        UserDefaults.standard.set(line, forKey: Self.key)
        let now = Self.fixed.union(answer.places)
        if now != last {
            last = now
            changed(now)
        }
    }
}
