# Read the original MSI tables. WiX dark can omit stock controls (DARK1059).
param([Parameter(Mandatory)][string]$Msi)
$ErrorActionPreference = 'Stop'
$installer = New-Object -ComObject WindowsInstaller.Installer
$database = $installer.OpenDatabase((Resolve-Path -LiteralPath $Msi).Path, 0)

function Read-MsiRows([string]$table, [string[]]$columns) {
    $fields = ($columns | ForEach-Object { '`' + $_ + '`' }) -join ','
    $view = $database.OpenView("SELECT $fields FROM " + '`' + $table + '`')
    try {
        [void]$view.Execute()
        while ($record = $view.Fetch()) {
            $row = @{}
            for ($i = 0; $i -lt $columns.Length; $i++) {
                $row[$columns[$i]] = $record.StringData($i + 1)
            }
            [pscustomobject]$row
        }
    } finally { [void]$view.Close() }
}

function Assert-MsiDialogs($dialogs, $controls, $events, $sequence, $actions) {
    $buttons = [Collections.Generic.Dictionary[string,string]]::new()
    foreach ($item in $controls) {
        $buttons.Add("$($item.Dialog_)/$($item.Control)", $item.Type)
    }
    foreach ($item in $events) {
        $key = "$($item.Dialog_)/$($item.Control_)"
        if ($item.Dialog_ -cnotin $dialogs -or !$buttons.ContainsKey($key)) {
            throw "MSI event references missing control $key"
        }
        if ($item.Event -in 'NewDialog','SpawnDialog','SpawnWaitDialog' -and $item.Argument -cnotin $dialogs) {
            throw "MSI $key references missing dialog $($item.Argument)"
        }
        if ($item.Event -eq 'DoAction' -and $item.Argument -cnotin $actions) {
            throw "MSI $key references missing action $($item.Argument)"
        }
    }
    if (!($sequence | Where-Object { $_.Action -ceq 'WelcomeDlg' -and [int]$_.Sequence -gt 0 }) -or
        !($sequence | Where-Object { $_.Action -ceq 'ExitDialog' -and $_.Sequence -eq '-1' })) {
        throw 'Missing MSI welcome or success sequence.'
    }
    function Assert-ButtonEvent($dialog, $button, $event, $argument) {
        $key = "$dialog/$button"
        if ($buttons[$key] -cne 'PushButton' -or !($events | Where-Object {
            $_.Dialog_ -ceq $dialog -and $_.Control_ -ceq $button -and
            $_.Event -ceq $event -and $_.Argument -ceq $argument
        })) { throw "Missing MSI button event $key $event $argument" }
    }
    Assert-ButtonEvent WelcomeDlg Next NewDialog InstallDirDlg
    Assert-ButtonEvent InstallDirDlg Back NewDialog WelcomeDlg
    Assert-ButtonEvent InstallDirDlg Next NewDialog VerifyReadyDlg
    Assert-ButtonEvent VerifyReadyDlg Back NewDialog InstallDirDlg
    Assert-ButtonEvent VerifyReadyDlg Install EndDialog Return
    Assert-ButtonEvent VerifyReadyDlg InstallNoShield EndDialog Return
    Assert-ButtonEvent ExitDialog Finish DoAction LaunchApplication
    Assert-ButtonEvent ExitDialog Finish EndDialog Return
}

$dialogs = (Read-MsiRows Dialog Dialog).Dialog
$controls = Read-MsiRows Control Dialog_,Control,Type
$events = Read-MsiRows ControlEvent Dialog_,Control_,Event,Argument
$sequence = Read-MsiRows InstallUISequence Action,Sequence
$actions = (Read-MsiRows CustomAction Action).Action
Assert-MsiDialogs $dialogs $controls $events $sequence $actions
Write-Output "Verified $($dialogs.Count) MSI dialogs and $($events.Count) control events."
