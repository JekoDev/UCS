param([Parameter(Mandatory)][string]$Msi)
. "$PSScriptRoot/../check-msi-layout.ps1" -Msi $Msi

# Each probe mutates exactly one in-memory row. Nothing is written to the MSI.
function Assert-RejectedChange($table,$key,$match,$field,$value,$expected) {
    $copy = $layout.Clone()
    $copy[$table] = @($layout[$table] | ForEach-Object { $_.PSObject.Copy() })
    $items = @($copy[$table] | Where-Object { $_.$key -ceq $match })
    if ($items.Count -ne 1) { throw "Invalid fixture $table.$key" }
    $items[0].$field = $value
    try {
        Assert-MsiLayout $copy $version
    } catch {
        if ($_.Exception.Message -like $expected) { return }
        throw
    }
    throw "Accepted unexpected change to $table.$field"
}

Assert-RejectedChange Properties Property ALLUSERS Value '2' '*identity or scope'
Assert-RejectedChange Directories Directory INSTALLDIR Directory_Parent DesktopFolder '*installation or Start menu*'
Assert-RejectedChange Files File Path FileName 'renamed.exe' '*payload layout'
Assert-RejectedChange Shortcuts Directory_ DesktopFolder Target '[!uc.exe]' '*shortcut in DesktopFolder'
Assert-RejectedChange Shortcuts Directory_ INSTALLDIR Arguments '/i [ProductCode]' '*uninstall shortcut'
Assert-RejectedChange Removals FileKey INSTALLDIR FileName '*.uc' '*explicit file removal'
Assert-RejectedChange Upgrades ActionProperty WIX_UPGRADE_DETECTED VersionMax '0.0.0' '*upgrade policy'
Assert-RejectedChange Conditions Condition 'NOT WIX_DOWNGRADE_DETECTED' Condition '1' '*upgrade policy'
Assert-RejectedChange Execution Action RemoveExistingProducts Sequence '1499' '*misordered installer action*'
Assert-RejectedChange Execution Action InvokeStandalone Condition '1' '*runtime or launch conditions'
Assert-RejectedChange Custom Action InvokeStandalone Target '/install' '*runtime or launch conditions'
Assert-MsiLayout $layout $version
'Verified rejection of 11 invalid MSI layout and lifecycle changes.'
