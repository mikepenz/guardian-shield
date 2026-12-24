import Foundation

/// A test of the daemon checks that this list matches the ecosystem modules.
/// Hosts whose traffic is handed to the daemon. Everything else stays untouched.
enum Registries {
    static let hosts = [
        "registry.npmjs.org",
        "pypi.org", "files.pythonhosted.org",
        "index.crates.io", "static.crates.io",
        "repo.maven.apache.org", "repo1.maven.org", "dl.google.com", "plugins.gradle.org",
    ]
    static let socketPath = "/Library/GuardianShield/extension.sock"
    static let daemonIdentifier = "com.mikepenz.guardianshield.daemon"
    static let team = "6H5PB3KS9X"
}
