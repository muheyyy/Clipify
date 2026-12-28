# Publishing Native updates

Use the existing muheyyy/Clipify repository. The Windows Installer upgrade code must remain unchanged across releases. Increase Cargo.toml to a strictly higher three-part numeric version. Keep major and minor at most 255 and patch at most 65535.

On the authorized Windows signing account, build with the Windows SDK, Rust MSVC and WiX 3.14. Pass -Wix with the WiX tools directory if the local Tauri cache is unavailable.

```powershell
cargo test --locked --release --bin clipify-native
cargo build --locked --release
./installer/package.ps1 -Sign
cargo test --locked --release --bin clipify-native updates::signed_package -- --ignored
```

Upload all three files from target/installer to the same public stable release, tagged v3.0.0 for version 3.0.0. Mark the release as latest. Use the same naming pattern for future versions.

- Clipify-Setup-3.0.0-x64.exe (recommended for manual installation, prompts for administrator approval)
- Clipify-Native-3.0.0-x64.msi
- Clipify-Native-3.0.0-x64.msi.sig

The updater uses the MSI and its matching .sig. Keep all release assets immutable. Repackaging changes the MSI and invalidates its matching signature.

The public key in assets/update.pub belongs to the Windows user CNG key Clipify.Native.Release.v1. Keep that key safe and arrange a protected backup before changing machines. Never publish private key material. The detached signature does not provide Windows Authenticode trust.

Before publication, use a disposable Windows VM to test a 2.4.8 upgrade, cancellation, launch, shortcut registration and library visibility. Test a signed later MSI on top of 3.0.0 before promising fully unattended upgrades.
