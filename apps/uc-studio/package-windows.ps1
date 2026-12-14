# Local unsigned x64 alpha packages. No install or publication.
param([string]$WixDark = (Join-Path $env:LOCALAPPDATA 'tauri/WixTools314/dark.exe'))
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Use PowerShell 7 on Windows.' }
$version = (Get-Content -Raw -LiteralPath "$PSScriptRoot/src-tauri/tauri.conf.json" | ConvertFrom-Json).version
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Expected a numeric MSI version.' }
$release = "$PSScriptRoot/src-tauri/target/x86_64-pc-windows-msvc/release"
$msi = "$release/bundle/msi/UC Studio_${version}_x64_en-US.msi"
$studio = "$release/uc-studio.exe"
$compiler = "$PSScriptRoot/../../target/release/uc.exe"
$notices = "$PSScriptRoot/../../THIRD_PARTY_NOTICES.txt"
& node "$PSScriptRoot/../../scripts/notices.mjs"
if ($LASTEXITCODE) { throw 'Third-party notice verification failed.' }
function Assert-SamePayload([string]$first, [string]$second) {
    if ((Get-FileHash -LiteralPath $first).Hash -ne (Get-FileHash -LiteralPath $second).Hash) {
        throw "Payload mismatch: $first and $second"
    }
}
Assert-SamePayload $compiler "$release/compiler/uc.exe"
Assert-SamePayload $notices "$release/THIRD_PARTY_NOTICES.txt"
& "$PSScriptRoot/check-msi-layout.ps1" -Msi $msi
function Assert-MsiStudio([string]$payload) {
    # Tauri patches the bundle marker for the MSI, then restores the loose exe.
    $bytes = [IO.File]::ReadAllBytes($studio)
    $text = [Text.Encoding]::ASCII.GetString($bytes)
    $marker = '__TAURI_BUNDLE_TYPE_VAR_UNK'
    $index = $text.IndexOf($marker, [StringComparison]::Ordinal)
    if ($index -lt 0 -or $index -ne $text.LastIndexOf($marker, [StringComparison]::Ordinal)) {
        throw 'Expected a unique Tauri bundle type marker.'
    }
    [Text.Encoding]::ASCII.GetBytes('MSI').CopyTo($bytes, ($index + $marker.Length - 3))
    $expected = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
    if ($expected -ne (Get-FileHash -LiteralPath $payload).Hash) { throw 'Unexpected Studio MSI payload.' }
}
$check = New-Item -ItemType Directory -Path "$PSScriptRoot/target/check-$([guid]::NewGuid())"
$xml = Join-Path $check.FullName 'package.wxs'
& $WixDark -nologo -x $check.FullName $msi -o $xml
if ($LASTEXITCODE) { throw 'MSI extraction failed.' }
[xml]$wix = Get-Content -LiteralPath $xml -Raw
$product = $wix.Wix.Product
if ($product.Version -ne $version -or $product.Manufacturer -ne 'LeafyPaw') { throw 'Unexpected MSI identity.' }
$dir = $product.SelectSingleNode(".//*[local-name()='Directory' and @Id='INSTALLDIR']")
$files = $product.SelectNodes(".//*[local-name()='File']")
$expected = @('uc-studio.exe','uc.exe','THIRD_PARTY_NOTICES.txt')
if ($files.Count -ne 3 -or (Compare-Object $expected @($files | ForEach-Object { $_.Name }) -CaseSensitive)) {
    throw 'Expected Studio, compiler and notices in the MSI.'
}
foreach ($file in $files) {
    $parent = $file.ParentNode.ParentNode
    $extracted = Join-Path $check.FullName "File/$($file.Id)"
    if ($file.Name -eq 'uc-studio.exe' -and $parent -eq $dir) {
        Assert-MsiStudio $extracted
    } elseif ($file.Name -eq 'THIRD_PARTY_NOTICES.txt' -and $parent -eq $dir) {
        Assert-SamePayload $notices $extracted
    } elseif ($file.Name -eq 'uc.exe' -and $parent.Name -eq 'compiler' -and $parent.ParentNode -eq $dir) {
        Assert-SamePayload $compiler $extracted
    } else { throw "Unexpected MSI file: $($file.Name)" }
}
$runtime = Join-Path $check.FullName 'Binary/MicrosoftEdgeWebView2RuntimeInstaller.exe'
$signature = Get-AuthenticodeSignature -LiteralPath $runtime
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '^CN=Microsoft Corporation,') {
    throw 'Invalid WebView2 installer signature.'
}
$stage = New-Item -ItemType Directory -Path "$check/portable"
New-Item -ItemType Directory -Path "$stage/compiler" | Out-Null
Copy-Item -LiteralPath $studio -Destination "$stage/uc-studio.exe"
Copy-Item -LiteralPath $compiler -Destination "$stage/compiler/uc.exe"
Copy-Item -LiteralPath $notices -Destination "$stage/THIRD_PARTY_NOTICES.txt"
$zip = "$check/UC-Studio-$version-x64-portable.zip"
[IO.Compression.ZipFile]::CreateFromDirectory($stage.FullName, $zip)
[IO.Compression.ZipFile]::ExtractToDirectory($zip, "$check/unpacked")
Assert-SamePayload $studio "$check/unpacked/uc-studio.exe"
Assert-SamePayload $compiler "$check/unpacked/compiler/uc.exe"
Assert-SamePayload $notices "$check/unpacked/THIRD_PARTY_NOTICES.txt"
$dist = New-Item -ItemType Directory -Force -Path "$PSScriptRoot/target/packages/$version"
$hashes = foreach ($source in @($msi,$zip)) {
    $name = Split-Path -Leaf $source
    Copy-Item -LiteralPath $source -Destination "$dist/$name"
    Assert-SamePayload $source "$dist/$name"
    (Get-FileHash -LiteralPath "$dist/$name").Hash.ToLowerInvariant() + "  " + $name
}
Set-Content -LiteralPath "$dist/SHA256SUMS.txt" -Value $hashes -Encoding ascii
Write-Output $dist.FullName
Write-Output $hashes
# Only remove files just extracted or staged by this invocation, never recurse
# through a caller-supplied path.
Remove-Item -LiteralPath $runtime, "$check/File/Path", "$stage/uc-studio.exe", "$stage/compiler/uc.exe", "$check/unpacked/uc-studio.exe", "$check/unpacked/compiler/uc.exe", $zip
