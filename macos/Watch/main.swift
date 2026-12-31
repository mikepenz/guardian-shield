import Darwin
import EndpointSecurity
import Foundation

// Says which program opens a file that holds secrets. It only watches: nothing is refused or changed.
// The service starts it while a person has watching turned on, and reads its output (crates/guardiand/src/watch.rs).
// Usage, as root: "Guardian Watch" <list of places> <home folder>...
// Each opening is a line of JSON on the output. It ends with whoever started it. Ctrl-C says who opened what, how often.

/// `code` 3 means that a person has to give the permission. The service knows the number.
func fail(_ text: String, _ code: Int32 = 1) -> Never {
    FileHandle.standardError.write(Data((text + "\n").utf8))
    exit(code)
}

let arguments = CommandLine.arguments
guard arguments.count >= 3 else { fail("usage: \(arguments[0]) <list of places> <home folder>...") }
guard let list = try? String(contentsOfFile: arguments[1], encoding: .utf8) else { fail("cannot read \(arguments[1])") }

func real(_ path: String) -> String? {
    guard let resolved = realpath(path, nil) else { return nil }
    defer { free(resolved) }
    return String(cString: resolved)
}
let homes = arguments.dropFirst(2).compactMap(real)

/// A home folder as `~`, so the output carries no name of a person.
func short(_ path: String) -> String {
    for home in homes where path.hasPrefix(home + "/") { return "~" + path.dropFirst(home.count) }
    return path
}

func text(_ token: es_string_token_t) -> String {
    guard token.length > 0, let data = token.data else { return "" }
    return String(decoding: UnsafeRawBufferPointer(start: data, count: token.length), as: UTF8.self)
}

/// Whether a path lies in a folder of installed packages.
func isPackage(_ folder: String) -> Bool {
    let folder = folder + "/"
    return folder.contains("/node_modules/") || folder.contains("/site-packages/")
}

/// What was said about a process when it started. A short-lived one is gone before we can ask about its openings.
struct Started {
    let program: String
    let parent: pid_t
    let inPackage: Bool
    var injected = false
}
var started: [pid_t: Started] = [:]
let processes = DispatchQueue(label: "processes")

/// What is known about a process: what was said when it started, or else what it says now.
func known(_ pid: pid_t) -> Started? {
    let before = processes.sync { started[pid] }
    var buffer = [CChar](repeating: 0, count: 4096)
    var bsd = proc_bsdinfo()
    let size = Int32(MemoryLayout<proc_bsdinfo>.size)
    guard proc_pidpath(pid, &buffer, UInt32(buffer.count)) > 0, proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &bsd, size) == size else { return before }
    // It can have changed its folder since it started.
    var folders = proc_vnodepathinfo()
    let length = Int32(MemoryLayout<proc_vnodepathinfo>.size)
    var inPackage = false
    if proc_pidinfo(pid, PROC_PIDVNODEPATHINFO, 0, &folders, length) == length {
        inPackage = isPackage(withUnsafeBytes(of: &folders.pvi_cdir.vip_path) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) })
    }
    var found = Started(program: String(cString: buffer), parent: pid_t(bsd.pbi_ppid), inPackage: inPackage || before?.inPackage == true)
    found.injected = before?.injected == true
    return found
}

/// The programs above a process, the nearest first.
func parents(of first: pid_t) -> [String] {
    var found: [String] = []
    var pid = first
    while pid > 1 && found.count < 8, let process = known(pid) {
        found.append(short(process.program))
        pid = process.parent
    }
    return found
}

/// A client of its own, since the one for openings only hears of chosen files.
var startClient: OpaquePointer?
let heard = es_new_client(&startClient) { _, message in
    if message.pointee.event_type == ES_EVENT_TYPE_NOTIFY_EXEC {
        let target = message.pointee.event.exec.target.pointee
        var exec = message.pointee.event.exec
        let injected = (0..<es_exec_env_count(&exec)).contains { text(es_exec_env(&exec, $0)).hasPrefix("DYLD_INSERT_LIBRARIES=") }
        let process = Started(
            program: text(target.executable.pointee.path),
            parent: target.ppid,
            inPackage: isPackage(text(message.pointee.event.exec.cwd.pointee.path)),
            injected: injected
        )
        let pid = audit_token_to_pid(target.audit_token)
        processes.sync { started[pid] = process }
    } else {
        let pid = audit_token_to_pid(message.pointee.process.pointee.audit_token)
        // Kept a moment, since its openings may still be on their way to us.
        processes.asyncAfter(deadline: .now() + 5) { started[pid] = nil }
    }
}

/// The watched paths and the line of the list that each stands for.
var places: [(path: String, folder: Bool, place: String)] = []
for place in list.split(separator: "\n").map(String.init) {
    for home in homes {
        let path = home + "/" + place
        let folder = place.hasSuffix("/")
        places.append((path, folder, place))
        // Events name the real file, so a link is followed.
        if let target = real(path).map({ $0 + (folder ? "/" : "") }), target != path {
            places.append((target, folder, place))
        }
    }
}

/// Only ever touched on `output`.
var counts: [String: Int] = [:]
var missed: UInt64 = 0
var expected: UInt64?
let output = DispatchQueue(label: "output")

var client: OpaquePointer?
let made = es_new_client(&client) { _, message in
    let process = message.pointee.process.pointee
    let opened = text(message.pointee.event.open.file.pointee.path)
    let file = short(opened)
    let place = places.first { $0.folder ? opened.hasPrefix($0.path) : opened == $0.path }?.place ?? ""
    let pid = audit_token_to_pid(process.audit_token)
    let parent = process.ppid
    let path = text(process.executable.pointee.path)
    // Asked at once, while it is most likely to be there.
    let now = known(pid)
    let above = parents(of: parent)
    let hash = withUnsafeBytes(of: process.cdhash) { Data($0) }
    let team = text(process.team_id), signing = text(process.signing_id)
    let signatureFlags = process.codesigning_flags, apple = process.is_platform_binary
    var event: [String: Any] = [
        "time": Int(message.pointee.time.tv_sec),
        "place": place,
        "file": file,
        "access": message.pointee.event.open.fflag & FWRITE != 0 ? "write" : "read",
        "program": short(path),
        "signing": signing,
        "team": team,
        "apple": apple,
        "cdhash": hash.map { String(format: "%02x", $0) }.joined(),
    ]
    let sequence = message.pointee.global_seq_num
    // What started is heard of on another queue, which may be a little behind.
    output.asyncAfter(deadline: .now() + 0.2) {
        // A gap in the numbers means that macOS dropped events because we were too slow.
        if let next = expected, sequence > next { missed += sequence - next }
        expected = sequence + 1
        event["missed"] = missed
        let proof = prove(path: path, team: team, identifier: signing, hash: hash, flags: signatureFlags, apple: apple)
        event["signed"] = proof.signed
        event["sealed"] = proof.sealed
        event["injected"] = now?.injected == true || known(pid)?.injected == true
        event["inPackage"] = now?.inPackage == true || known(pid)?.inPackage == true
        event["parents"] = above.isEmpty ? parents(of: parent) : above
        counts["\(short(path))  \(file)", default: 0] += 1
        guard let line = try? JSONSerialization.data(withJSONObject: event, options: [.sortedKeys, .withoutEscapingSlashes]) else { return }
        FileHandle.standardOutput.write(line + Data("\n".utf8))
    }
}
func require(_ result: es_new_client_result_t) {
    switch result {
    case ES_NEW_CLIENT_RESULT_SUCCESS: return
    case ES_NEW_CLIENT_RESULT_ERR_NOT_ENTITLED: fail("not entitled: the provisioning profile does not allow Endpoint Security")
    case ES_NEW_CLIENT_RESULT_ERR_NOT_PERMITTED: fail("not permitted: Full Disk Access is needed", 3)
    case ES_NEW_CLIENT_RESULT_ERR_NOT_PRIVILEGED: fail("not privileged: run it as root")
    default: fail("Endpoint Security refused the client (\(result.rawValue))")
    }
}
require(made)
require(heard)
guard let client, let startClient else { fail("Endpoint Security gave no client") }
var starts = [ES_EVENT_TYPE_NOTIFY_EXEC, ES_EVENT_TYPE_NOTIFY_EXIT]
guard es_subscribe(startClient, &starts, UInt32(starts.count)) == ES_RETURN_SUCCESS else { fail("cannot hear of new programs") }

// Turned around, so that only the watched places arrive instead of every file of the Mac.
guard es_unmute_all_target_paths(client) == ES_RETURN_SUCCESS,
      es_invert_muting(client, ES_MUTE_INVERSION_TYPE_TARGET_PATH) == ES_RETURN_SUCCESS
else { fail("cannot limit the events to chosen paths") }

for watched in places {
    // A folder stands for everything in it.
    let kind = watched.folder ? ES_MUTE_PATH_TYPE_TARGET_PREFIX : ES_MUTE_PATH_TYPE_TARGET_LITERAL
    guard es_mute_path(client, watched.path, kind) == ES_RETURN_SUCCESS else { fail("cannot watch \(watched.path)") }
}

var events = [ES_EVENT_TYPE_NOTIFY_OPEN]
guard es_subscribe(client, &events, UInt32(events.count)) == ES_RETURN_SUCCESS else { fail("cannot subscribe") }
FileHandle.standardError.write(Data("watching \(places.count) paths below \(homes.count) home folders\n".utf8))

// Nobody reads the output once the service is gone, and it must not go on as root then.
let parent = DispatchSource.makeProcessSource(identifier: getppid(), eventMask: .exit, queue: output)
parent.setEventHandler { exit(0) }
parent.resume()

let stops = [SIGINT, SIGTERM].map { number in
    signal(number, SIG_IGN)
    let source = DispatchSource.makeSignalSource(signal: number, queue: output)
    source.setEventHandler {
        var report = "\nopened how often, by which program (\(missed) events missed):\n"
        for (what, count) in counts.sorted(by: { $0.value > $1.value }) { report += "\(count)\t\(what)\n" }
        FileHandle.standardError.write(Data(report.utf8))
        exit(0)
    }
    source.resume()
    return source
}
dispatchMain()
