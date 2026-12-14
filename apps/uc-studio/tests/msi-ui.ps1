param([Parameter(Mandatory)][string]$Msi)
# Only filter rows in memory. The MSI stays open read-only.
. "$PSScriptRoot/../check-msi-ui.ps1" -Msi $Msi
function Confirm-Rejection($check,$expected) {
try { & $check } catch { if ($_.Exception.Message -like $expected) { $_.Exception.Message; return }; throw }
throw 'Unexpected success'
}
Confirm-Rejection { Assert-MsiDialogs $dialogs ($controls | Where-Object { $_.Dialog_ -ne 'ExitDialog' -or $_.Control -ne 'Finish' }) $events $sequence $actions } '*missing control ExitDialog/Finish'
Confirm-Rejection { Assert-MsiDialogs $dialogs $controls ($events | Where-Object { $_.Dialog_ -ne 'WelcomeDlg' -or $_.Argument -ne 'InstallDirDlg' }) $sequence $actions } '*WelcomeDlg/Next NewDialog InstallDirDlg'
Confirm-Rejection { Assert-MsiDialogs $dialogs $controls $events ($sequence | Where-Object Action -ne 'ExitDialog') $actions } '*success sequence*'
Confirm-Rejection { Assert-MsiDialogs $dialogs $controls $events $sequence ($actions | Where-Object {$_ -ne 'LaunchApplication'}) } '*missing action LaunchApplication'
