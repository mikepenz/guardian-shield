use std::{env, process::Command};

fn main() {
    let out = env::var("OUT_DIR").unwrap();
    let sdk = Command::new("xcrun").arg("--show-sdk-path").output().expect("Xcode is installed").stdout;
    let built = Command::new("xcrun")
        .args(["swiftc", "-O", "-swift-version", "5", "-parse-as-library", "-emit-library", "-static", "-module-name", "Bridge"])
        .args(["-target", "arm64-apple-macosx15.0", "bridge.swift", "-o", &format!("{out}/libbridge.a")])
        .status()
        .unwrap();
    assert!(built.success(), "the Swift part did not compile");
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-search=native={}/usr/lib/swift", String::from_utf8(sdk).unwrap().trim());
    println!("cargo:rustc-link-lib=static=bridge");
    for f in
        ["AppKit", "Foundation", "LocalAuthentication", "NetworkExtension", "ServiceManagement", "SystemExtensions", "UserNotifications"]
    {
        println!("cargo:rustc-link-lib=framework={f}");
    }
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rerun-if-changed=bridge.swift");
    tauri_build::build();
}
