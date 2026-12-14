# Run only the locally built compiler, after checking the extracted bytes.
param([string]$Python = "python.exe")
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$studio = (Resolve-Path "$PSScriptRoot/..").Path
$version = (Get-Content -Raw "$studio/src-tauri/tauri.conf.json" | ConvertFrom-Json).version
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Unexpected Studio version' }
$zip = "$studio/target/packages/$version/UC-Studio-$version-x64-portable.zip"
$compiler = "$studio/../../target/release/uc.exe"
$python = (Get-Command $Python -CommandType Application | Select-Object -First 1).Source
$folder = New-Item -ItemType Directory -Path "$studio/target/portable-check-$([guid]::NewGuid())"
$uc = Join-Path $folder.FullName 'uc.exe'
$archive = [IO.Compression.ZipFile]::OpenRead($zip)
try {
    $files = @('uc-studio.exe','compiler/uc.exe','THIRD_PARTY_NOTICES.txt')
    if ($archive.Entries.Count -ne 3 -or (Compare-Object $files $archive.Entries.FullName -CaseSensitive)) {
        throw 'Unexpected portable ZIP contents'
    }
    $stream = $archive.GetEntry('THIRD_PARTY_NOTICES.txt').Open()
    try {
        $actual = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash
        $expected = (Get-FileHash -LiteralPath "$studio/../../THIRD_PARTY_NOTICES.txt").Hash
        if ($actual -ne $expected) { throw 'Stale portable notices' }
    } finally { $stream.Dispose() }
    $entry = $archive.GetEntry('compiler/uc.exe')
    if (!$entry) { throw 'Missing portable compiler' }
    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $uc)
} finally {
    $archive.Dispose()
}
Push-Location $folder.FullName
try {
    if ((Get-FileHash $uc).Hash -ne (Get-FileHash $compiler).Hash) { throw 'Stale portable compiler' }
    & $uc project init demo --source-root src --target python
    if ($LASTEXITCODE) { throw 'Project creation failed' }
    Set-Location demo
    Set-Content src/check.uc '@test fn first() { assert(false, "expected"); } @test fn second() { print("verified"); }' -Encoding utf8NoBOM
    $cases = & $uc test --list --json | ConvertFrom-Json
    if ($LASTEXITCODE -or ($cases.tests.name -join ',') -ne 'first,second') { throw 'Unexpected test inventory' }
    foreach ($case in $cases.tests) {
        & $uc test --emit $case.name | Set-Content check.py -Encoding utf8NoBOM
        if ($LASTEXITCODE) { throw 'Python test emission failed' }
        $result = & $python -I -S check.py 2>&1
        if ($case.name -eq 'first' -and (!$LASTEXITCODE -or ($result -join ' ') -notmatch 'UC assertion failed: expected')) {
            throw 'Expected an assertion failure'
        }
        if ($case.name -eq 'second' -and ($LASTEXITCODE -or ($result -join ' ') -ne 'verified')) {
            throw 'Expected successful test output'
        }
        "Verified " + $case.name
    }
    Add-Content src/check.uc 'fn main() {}' -Encoding utf8NoBOM
    $rust = & $uc test src/check.uc --emit first --target rust
    if ($LASTEXITCODE -or !($rust -match 'track_caller')) { throw 'Missing Rust test location support' }
    "Rust test location support verified"
} finally {
    Pop-Location
    Remove-Item -LiteralPath $uc
}
