import Foundation
import Security

// Whether a program is who it says. The names that come with a process are what its signature says about itself, and
// anyone can write any name. What counts is Apple's certificate over exactly the code that runs.

struct Proof {
    /// Apple vouches for the developer and the identifier.
    let signed: Bool
    /// Signed, and nobody else can put code into it. Without this, the signature says little about what runs.
    let sealed: Bool
}

// From <kern/cs_blobs.h>.
private let valid: UInt32 = 0x1, debuggable: UInt32 = 0x4, hardened: UInt32 = 0x10000, debugged: UInt32 = 0x1000_0000
/// With this entitlement, whoever starts a program can make it load their code.
private let opening = "com.apple.security.cs.allow-dyld-environment-variables"

/// By the fingerprint of the code, which names exactly what was checked.
private var vouched: [Data: (signed: Bool, open: Bool)] = [:]

private func check(path: String, team: String, identifier: String, hash: Data) -> (signed: Bool, open: Bool) {
    // Both go into a requirement, as text that a program chose.
    let plain = { (text: String) in !text.isEmpty && !text.unicodeScalars.contains { $0 == "\"" || $0 == "\\" || $0.value < 32 } }
    guard plain(team), plain(identifier) else { return (false, true) }
    // The second kind is what the App Store signs, where Apple itself vouches for the developer.
    let text = "anchor apple generic and identifier \"\(identifier)\" and "
        + "(certificate leaf[subject.OU] = \"\(team)\" or certificate leaf[field.1.2.840.113635.100.6.1.9] exists)"
    var requirement: SecRequirement?
    var code: SecStaticCode?
    guard SecRequirementCreateWithString(text as CFString, [], &requirement) == errSecSuccess,
          SecStaticCodeCreateWithPath(URL(fileURLWithPath: path) as CFURL, [], &code) == errSecSuccess, let code
    else { return (false, true) }
    // The kernel checks the pages against the fingerprint as they are loaded, so the signature over it is what is left.
    let flags = SecCSFlags(rawValue: kSecCSDoNotValidateResources | kSecCSDoNotValidateExecutable).union(.noNetworkAccess)
    guard SecStaticCodeCheckValidity(code, flags, requirement) == errSecSuccess else { return (false, true) }
    var found: CFDictionary?
    guard SecCodeCopySigningInformation(code, SecCSFlags(rawValue: kSecCSSigningInformation | kSecCSRequirementInformation), &found) == errSecSuccess,
          let info = found as? [String: Any],
          // The file may not be what was started: replaced since, or another architecture.
          info[kSecCodeInfoUnique as String] as? Data == hash
    else { return (false, true) }
    let entitlements = info[kSecCodeInfoEntitlementsDict as String] as? [String: Any]
    return (true, entitlements?[opening] as? Bool == true)
}

/// Only ever called on one queue.
func prove(path: String, team: String, identifier: String, hash: Data, flags: UInt32, apple: Bool) -> Proof {
    let running = flags & valid != 0 && flags & (debuggable | debugged) == 0
    // What is a part of macOS, the kernel says.
    if apple { return Proof(signed: true, sealed: running) }
    guard !team.isEmpty, !hash.isEmpty else { return Proof(signed: false, sealed: false) }
    let found = vouched[hash] ?? check(path: path, team: team, identifier: identifier, hash: hash)
    // A refusal is asked about again: the file may only have been replaced for a moment.
    if found.signed { vouched[hash] = found }
    return Proof(signed: found.signed, sealed: found.signed && running && flags & hardened != 0 && !found.open)
}
