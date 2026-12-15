# Inspect the built MSI database read-only. No install or repair is invoked.
param([Parameter(Mandatory)][string]$Msi, [ValidateSet('0.0.99')][string]$ExpectedVersion)
. "$PSScriptRoot/check-msi-ui.ps1" -Msi $Msi
$version = (Get-Content -Raw -LiteralPath "$PSScriptRoot/src-tauri/tauri.conf.json" | ConvertFrom-Json).version
if ($ExpectedVersion) { $version = $ExpectedVersion }
$layout = @{
    Properties = @(Read-MsiRows Property Property,Value)
    Directories = @(Read-MsiRows Directory Directory,Directory_Parent,DefaultDir)
    Components = @(Read-MsiRows Component Component,Directory_,Attributes)
    Files = @(Read-MsiRows File File,FileName,Component_)
    Shortcuts = @(Read-MsiRows Shortcut Shortcut,Directory_,Name,Target,Arguments,WkDir)
    Removals = @(Read-MsiRows RemoveFile FileKey,FileName,DirProperty,InstallMode)
    Upgrades = @(Read-MsiRows Upgrade UpgradeCode,VersionMin,VersionMax,Attributes,ActionProperty)
    Conditions = @(Read-MsiRows LaunchCondition Condition)
    Execution = @(Read-MsiRows InstallExecuteSequence Action,Condition,Sequence)
    Custom = @(Read-MsiRows CustomAction Action,Type,Source,Target)
}

function Assert-MsiLayout($data, [string]$expectedVersion) {
    $properties = @{}
    foreach ($row in $data.Properties) { $properties.Add($row.Property, $row.Value) }
    if ($properties.ProductName -cne 'UC Studio' -or $properties.Manufacturer -cne 'LeafyPaw' -or
        $properties.ProductVersion -cne $expectedVersion -or $properties.ALLUSERS -ne '1' -or
        $properties.ProductCode -notmatch '^\{[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\}$' -or
        $properties.UpgradeCode -ne '{03B9C44B-6135-58A6-B12C-B76F953A5ACB}') {
        throw 'Unexpected UC Studio MSI identity or scope'
    }
    function LongName([string]$value) { ($value -split '\|')[-1] }
    $dirs = @{}
    foreach ($row in $data.Directories) { $dirs.Add($row.Directory, $row) }
    if ($dirs.INSTALLDIR.Directory_Parent -cne 'ProgramFiles64Folder' -or
        (LongName $dirs.INSTALLDIR.DefaultDir) -cne 'UC Studio' -or
        $dirs.ApplicationProgramsFolder.Directory_Parent -cne 'ProgramMenuFolder' -or
        (LongName $dirs.ApplicationProgramsFolder.DefaultDir) -cne 'UC Studio') {
        throw 'Unexpected installation or Start menu directory'
    }
    $locations = @{}
    foreach ($row in $data.Components) {
        if (!([int]$row.Attributes -band 256)) { throw 'Expected a 64-bit component' }
        $locations.Add($row.Component,$row.Directory_)
    }
    $payload = @{}
    foreach ($row in $data.Files) {
        $payload.Add((LongName $row.FileName), $locations[$row.Component_])
    }
    $compiler = $dirs[[string]$payload['uc.exe']]
    if ($payload.Count -ne 3 -or $payload['uc-studio.exe'] -cne 'INSTALLDIR' -or
        $payload['THIRD_PARTY_NOTICES.txt'] -cne 'INSTALLDIR' -or
        $compiler.Directory_Parent -cne 'INSTALLDIR' -or $compiler.DefaultDir -cne 'compiler' -or
        !($data.Files | Where-Object { $_.File -ceq 'Path' -and (LongName $_.FileName) -ceq 'uc-studio.exe' })) {
        throw 'Unexpected installed payload layout'
    }
    if ($data.Shortcuts.Count -ne 3) { throw 'Unexpected shortcut count' }
    foreach ($destination in 'DesktopFolder','ApplicationProgramsFolder') {
        $link = $data.Shortcuts | Where-Object Directory_ -CEQ $destination
        if ((LongName $link.Name) -cne 'UC Studio' -or $link.WkDir -cne 'INSTALLDIR' -or
            $link.Target -cne '[!Path]' -or $link.Arguments) { throw "Invalid shortcut in $destination" }
    }
    $remove = $data.Shortcuts | Where-Object Directory_ -CEQ INSTALLDIR
    if ($remove.Target -cne '[System64Folder]msiexec.exe' -or $remove.Arguments -cne '/x [ProductCode]' -or
        (LongName $remove.Name) -cne 'Uninstall UC Studio') { throw 'Unexpected uninstall shortcut' }
    foreach ($row in $data.Removals) {
        if ($row.FileName -or $row.InstallMode -ne '2' -or
            $row.DirProperty -cnotin 'INSTALLDIR','DesktopFolder','ApplicationProgramsFolder') {
            throw 'Unexpected explicit file removal'
        }
    }
    $upgrade = $data.Upgrades | Where-Object ActionProperty -CEQ WIX_UPGRADE_DETECTED
    $downgrade = $data.Upgrades | Where-Object ActionProperty -CEQ WIX_DOWNGRADE_DETECTED
    if ($data.Upgrades.Count -ne 2 -or $upgrade.UpgradeCode -ne $properties.UpgradeCode -or
        $downgrade.UpgradeCode -ne $properties.UpgradeCode -or $upgrade.VersionMax -ne $expectedVersion -or
        $upgrade.VersionMin -or $upgrade.Attributes -ne '513' -or $downgrade.VersionMin -ne $expectedVersion -or
        $downgrade.VersionMax -or $downgrade.Attributes -ne '2' -or
        'NOT WIX_DOWNGRADE_DETECTED' -cnotin $data.Conditions.Condition) { throw 'Unexpected upgrade policy' }
    $steps = @{}
    foreach ($step in $data.Execution) { $steps.Add($step.Action,$step) }
    $previous = 0
    foreach ($action in 'FindRelatedProducts','LaunchConditions','InstallInitialize','RemoveExistingProducts',
        'RemoveShortcuts','RemoveFiles','InstallFiles','CreateShortcuts','InvokeStandalone','InstallFinalize','LaunchApplication') {
        $position = [int]$steps[$action].Sequence
        if ($position -le $previous) { throw "Missing or misordered installer action $action" }
        $previous = $position
    }
    $runtime = $data.Custom | Where-Object Action -CEQ InvokeStandalone
    if ($runtime.Source -cne 'MicrosoftEdgeWebView2RuntimeInstaller.exe' -or $runtime.Target -cne '/silent /install' -or
        $runtime.Type -ne '1026' -or $steps.InvokeStandalone.Condition -cne 'NOT(REMOVE OR INSTALLED_WEBVIEW2_VERSION)' -or
        $steps.LaunchApplication.Condition -cne 'AUTOLAUNCHAPP AND NOT Installed') {
        throw 'Unexpected runtime or launch conditions'
    }
}

Assert-MsiLayout $layout $version
Write-Output "Verified $version MSI file destinations, shortcuts, upgrade policy and offline runtime conditions."
