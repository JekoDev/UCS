# Local default only inspects the package. Installation is for the disposable
# GitHub-hosted Windows job in windows-alpha.yml, never a developer desktop.
param(
    [Parameter(Mandatory)][string]$PackageDir,
    [switch]$HostedInstall
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or ![Environment]::Is64BitProcess) { throw 'Use 64-bit PowerShell 7 on Windows' }
$studioRoot = (Resolve-Path "$PSScriptRoot/..").Path
$version = (Get-Content -Raw "$studioRoot/src-tauri/tauri.conf.json" | ConvertFrom-Json).version
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Unexpected Studio version' }
$packageRoot = (Resolve-Path -LiteralPath $PackageDir).Path
$msiName = "UC Studio_" + $version + "_x64_en-US.msi"
$zipName = "UC-Studio-$version-x64-portable.zip"
$msiPath = Join-Path $packageRoot $msiName
$zipPath = Join-Path $packageRoot $zipName
$digests = @(Get-Content -LiteralPath (Join-Path $packageRoot 'SHA256SUMS.txt'))
$expected = foreach ($name in $msiName,$zipName) {
    $digest = (Get-FileHash -LiteralPath (Join-Path $packageRoot $name)).Hash.ToLowerInvariant()
    "$digest  $name"
}
if ($digests.Count -ne 2 -or (Compare-Object $expected $digests -CaseSensitive)) {
    throw 'Package digest or name mismatch'
}
. "$studioRoot/check-msi-layout.ps1" -Msi $msiPath
$product = ($layout.Properties | Where-Object Property -eq ProductCode).Value
$noticesHash = (Get-FileHash -LiteralPath "$studioRoot/../../THIRD_PARTY_NOTICES.txt").Hash
$archive = [IO.Compression.ZipFile]::OpenRead($zipPath)
try {
    $names = @('uc-studio.exe','compiler/uc.exe','THIRD_PARTY_NOTICES.txt')
    if ($archive.Entries.Count -ne 3 -or (Compare-Object $names $archive.Entries.FullName -CaseSensitive)) {
        throw 'Unexpected ZIP contents'
    }
    function Get-ZipDigest($name) {
        $stream = $archive.GetEntry($name).Open()
        try { (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash }
        finally { $stream.Dispose() }
    }
    if ((Get-ZipDigest 'THIRD_PARTY_NOTICES.txt') -ne $noticesHash) { throw 'Notice draft mismatch' }
    $compilerHash = Get-ZipDigest 'compiler/uc.exe'
    $entry = $archive.GetEntry('uc-studio.exe')
    if ($entry.Length -gt 128MB) { throw 'Unexpected Studio payload size' }
    $stream = $entry.Open()
    $buffer = [IO.MemoryStream]::new()
    try {
        $stream.CopyTo($buffer)
        $bytes = $buffer.ToArray()
    } finally { $stream.Dispose(); $buffer.Dispose() }
    # Reconstruct the one marker that Tauri changes for MSI builds.
    $text = [Text.Encoding]::ASCII.GetString($bytes)
    $marker = '__TAURI_BUNDLE_TYPE_VAR_UNK'
    $offset = $text.IndexOf($marker,[StringComparison]::Ordinal)
    if ($offset -lt 0 -or $offset -ne $text.LastIndexOf($marker,[StringComparison]::Ordinal)) {
        throw 'Missing or ambiguous Tauri marker'
    }
    [Text.Encoding]::ASCII.GetBytes('MSI').CopyTo($bytes,$offset + $marker.Length - 3)
    $studioHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
} finally { $archive.Dispose() }
"Verified package pair and notice draft. Expected installed Studio SHA-256 $studioHash"
if (!$HostedInstall) { return }

if ($env:GITHUB_ACTIONS -cne 'true' -or $env:UC_INSTALL_RUNNER -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or
    $env:GITHUB_JOB -cne 'install' -or !$env:RUNNER_TEMP) {
    throw 'Installation requires the dedicated disposable Windows runner job'
}
$base = Join-Path $env:ProgramFiles 'UC Studio'
$config = Join-Path $env:APPDATA 'com.leafypaw.ucstudio'
$registration = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$product"
$desktop = Join-Path ([Environment]::GetFolderPath('CommonDesktopDirectory')) 'UC Studio.lnk'
$menu = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'UC Studio/UC Studio.lnk'
foreach ($path in $base,$config,$desktop,$menu,$registration,'HKCU:\Software\LeafyPaw\UC Studio') {
    if (Test-Path -LiteralPath $path) { throw "Expected a clean runner, found $path" }
}
$upgrade = ($layout.Properties | Where-Object Property -eq UpgradeCode).Value
if ($installer.RelatedProducts($upgrade) | Where-Object { $_ }) { throw 'Related product already installed' }
$work = (New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP "UC test $([guid]::NewGuid())")).FullName
$compiler = Join-Path $base 'compiler/uc.exe'
$studio = Join-Path $base 'uc-studio.exe'
$removeLink = Join-Path $base 'Uninstall UC Studio.lnk'
$notices = Join-Path $base 'THIRD_PARTY_NOTICES.txt'
$project = Join-Path $work 'Sample project'
$state = Join-Path $config 'state.json'
$draft = Join-Path $config 'recovery-snapshots/0123456789abcdef.json'
$seed = @{}
function Save-Fixture([string]$path,[string]$content) {
    if (Test-Path -LiteralPath $path) { throw 'Unexpected existing test file' }
    Set-Content -LiteralPath $path -Value $content -Encoding utf8NoBOM
    $seed[$path] = (Get-FileHash -LiteralPath $path).Hash
}
function Assert-Fixtures {
    foreach ($path in $seed.Keys) {
        if ((Get-FileHash -LiteralPath $path).Hash -ne $seed[$path]) { throw "Changed fixture $path" }
    }
}
function Invoke-InstallerTest([string]$operation,[string]$package) {
    $log = Join-Path $work "$operation.log"
    $process = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -WindowStyle Hidden -PassThru -Wait -ArgumentList @(
        "/$operation", ('"' + $package + '"'), '/qn', '/norestart', '/L*v', ('"' + $log + '"')
    )
    if ($process.ExitCode -ne 0) {
        Select-String -LiteralPath $log -Pattern 'Return value 3' -Context 5,0
        throw "Windows Installer /$operation failed with $($process.ExitCode)"
    }
}
function Assert-Installation {
    if ((Get-ItemPropertyValue -LiteralPath $registration -Name DisplayVersion) -ne $version) { throw 'Wrong registered version' }
    if ((Get-FileHash -LiteralPath $studio).Hash -ne $studioHash -or
        (Get-FileHash -LiteralPath $compiler).Hash -ne $compilerHash -or
        (Get-FileHash -LiteralPath $notices).Hash -ne $noticesHash) { throw 'Installed files differ from package' }
    $shell = New-Object -ComObject WScript.Shell
    foreach ($path in $desktop,$menu) {
        if (!(Test-Path -LiteralPath $path) -or $shell.CreateShortcut($path).TargetPath -ne $studio) {
            throw "Wrong Studio shortcut $path"
        }
    }
    if (!(Test-Path -LiteralPath $removeLink) -or $shell.CreateShortcut($removeLink).Arguments -ne "/x $product") {
        throw 'Unexpected uninstall link'
    }
    Assert-Fixtures
}

[void](New-Item -ItemType Directory -Path (Split-Path -Parent $draft))
Save-Fixture $state '{"open_files":[],"dirty_sources":[],"fixture":"preserve settings"}'
Save-Fixture $draft '{"fixture":"preserve unsaved text"}'
$installed = $false
try {
    Invoke-InstallerTest i $msiPath
    $installed = $true
    Assert-Installation
    Push-Location $work
    try {
        & $compiler project init 'Sample project' --source-root src --target python
        if ($LASTEXITCODE) { throw 'Installed compiler could not initialize a project' }
    } finally { Pop-Location }
    Push-Location $project
    try {
        & $compiler project build
        if ($LASTEXITCODE -or !(Test-Path -LiteralPath 'build/main.py')) { throw 'Installed compiler failed to generate Python' }
    } finally { Pop-Location }
    foreach ($file in Get-ChildItem -LiteralPath $project -File -Recurse) {
        $seed[$file.FullName] = (Get-FileHash -LiteralPath $file.FullName).Hash
    }
    Invoke-InstallerTest fa $product
    Assert-Installation
} finally {
    if ($installed) { Invoke-InstallerTest x $product }
}
foreach ($path in $studio,$compiler,$notices,$desktop,$menu,$removeLink,$registration) {
    if (Test-Path -LiteralPath $path) { throw "Uninstall retained $path" }
}
Assert-Fixtures
'Verified installation, shortcuts, installed compiler, repair, uninstall and fixture preservation.'
