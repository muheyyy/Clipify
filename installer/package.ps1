param([string]$Wix = "$env:USERPROFILE\AppData\Local\tauri\WixTools314", [switch]$Sign)
$ErrorActionPreference="Stop"
Set-Location "$PSScriptRoot\.."
$version=(Get-Item target/release/clipify-native.exe).VersionInfo.ProductVersion
if ($version -notmatch '^\d+\.\d+\.\d+$' -or !(Select-String -Quiet -SimpleMatch ('version="'+$version+'"') Cargo.toml)){throw "Rebuild with cargo build --locked --release"}
$dir="target\installer"
New-Item -ItemType Directory -Force $dir | Out-Null
$file="$dir\Clipify-Native-$version-x64.msi"
$license="{\rtf1\ansi\fs20 This upgrade replaces older Clipify installations. Save pending replays first. Use Install and restart inside Clipify to close both apps automatically. For manual setup, quit Clipify and Mixer first. Saved videos are not removed.\par\par "+((Get-Content LICENSE) -join "\par ")+"}"
Set-Content "$dir\license.rtf" $license -Encoding ascii
& "$Wix\candle.exe" -nologo -arch x64 "-dVersion=$version" -out "$dir\Native.wixobj" installer\Native.wxs
if($LASTEXITCODE){throw "WiX compile failed"}
& "$Wix\light.exe" -nologo -ext WixUIExtension -cultures:en-us -out $file "$dir\Native.wixobj"
if($LASTEXITCODE){throw "WiX link failed"}
$env:CLIPIFY_SETUP_MSI=(Resolve-Path $file).Path
try {
    cargo build --locked --offline --release --features setup-exe --bin clipify-setup
    if($LASTEXITCODE){throw "Setup EXE build failed"}
    Copy-Item -LiteralPath "target/release/clipify-setup.exe" -Destination "$dir/Clipify-Setup-$version-x64.exe" -Force
} finally { Remove-Item Env:CLIPIFY_SETUP_MSI }
if($Sign){
    $key=[Security.Cryptography.CngKey]::Open("Clipify.Native.Release.v1")
    $pub=$key.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)
    if([Convert]::ToBase64String([byte[]](@(4)+$pub[8..71])) -ne [Convert]::ToBase64String([IO.File]::ReadAllBytes((Resolve-Path assets/update.pub)))){throw "Wrong signing key"}
    $signer=[Security.Cryptography.ECDsaCng]::new($key)
    $path=(Resolve-Path $file).Path
    $payload=[byte[]]([Text.Encoding]::ASCII.GetBytes("Clipify Native $version`n")+[IO.File]::ReadAllBytes($path))
    $signature=$signer.SignData($payload,[Security.Cryptography.HashAlgorithmName]::SHA256)
    [IO.File]::WriteAllBytes("$path.sig",$signature)
    $signer.Dispose()
    $key.Dispose()
}
Get-FileHash $file
