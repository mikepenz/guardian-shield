import Foundation

/// What is handed to the daemon until it says more itself, always over HTTPS. Everything else stays untouched.
/// A test of the daemon checks that this list matches the ecosystem modules.
enum Registries {
    static let hosts = [
        "registry.npmjs.org", "registry.yarnpkg.com", "registry.npmjs.com",
        "pypi.org", "files.pythonhosted.org",
        "index.crates.io", "static.crates.io",
        "repo.maven.apache.org", "repo1.maven.org", "dl.google.com", "plugins.gradle.org",
        "rubygems.org", "index.rubygems.org", "api.rubygems.org", "www.rubygems.org", "bundler.rubygems.org",
        // Also serves container images. The daemon checks only what Homebrew asks for.
        "ghcr.io",
        "proxy.golang.org",
        "api.nuget.org", "globalcdn.nuget.org",
        "pub.dev", "pub.dartlang.org",
        "cloud.r-project.org", "cran.r-project.org", "cran.rstudio.com",
        "repo.hex.pm",
        "hackage.haskell.org", "hackage-content.haskell.org", "casa.stackage.org",
        "repo.packagist.org",
    ]
    static let socketPath = "/Library/GuardianShield/extension.sock"
    static let daemonIdentifier = "com.mikepenz.guardianshield.daemon"
    static let team = "6H5PB3KS9X"
}
