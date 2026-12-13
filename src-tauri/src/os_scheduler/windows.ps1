$ErrorActionPreference = 'Stop'
$env:PSModulePath = [IO.Path]::Combine($PSHOME, 'Modules')
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$action = $env:UPDAINIUM_SCHEDULER_ACTION
if ($action -eq 'available') {
    if (!(Get-Command Get-ScheduledTask,Register-ScheduledTask,Unregister-ScheduledTask -ErrorAction Stop)) { throw 'Task Scheduler unavailable' }
    'available'; return
}
$name = $env:UPDAINIUM_SCHEDULER_NAME
$exe = $env:UPDAINIUM_SCHEDULER_EXE
if ($name -notmatch '^updainium-scheduler-[a-f0-9]{20}$' -or $exe -notmatch '^[A-Za-z]:\\' -or $exe -match '[\x00-\x1f"]') { throw 'Invalid scheduler binding' }
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$marker = "Updainium owned scheduler v1 $name"
function Read-Task {
    $failures = @()
    $tasks = @(Get-ScheduledTask -TaskPath '\' -TaskName $name -ErrorAction SilentlyContinue -ErrorVariable failures)
    if (@($failures | Where-Object { $_.CategoryInfo.Category -ne 'ObjectNotFound' }).Count -gt 0 -or $tasks.Count -gt 1) { throw 'Cannot inspect task' }
    if ($tasks.Count -eq 1) { return $tasks[0] }
    return $null
}
# Task Scheduler exports both explicit settings and schema defaults. Compare
# effective values, not XML spelling, before treating a task as ours.
function Test-TaskBoolean($node, [string]$name, [bool]$default, [bool]$expected) {
    $items = @($node.ChildNodes | Where-Object { $_.NodeType -eq 'Element' -and $_.LocalName -eq $name })
    if ($items.Count -eq 0) { return ($default -eq $expected) }
    if ($items.Count -ne 1) { return $false }
    try { return ([Xml.XmlConvert]::ToBoolean($items[0].InnerText.Trim()) -eq $expected) }
    catch { return $false }
}
function Test-TaskDuration($node, [string]$name, [TimeSpan]$expected) {
    $items = @($node.ChildNodes | Where-Object { $_.NodeType -eq 'Element' -and $_.LocalName -eq $name })
    if ($items.Count -ne 1) { return $false }
    try { return ([Xml.XmlConvert]::ToTimeSpan($items[0].InnerText.Trim()) -eq $expected) }
    catch { return $false }
}
function Test-OwnedSettings($settings) {
    if (!$settings) { return $false }
    return (
        $settings.MultipleInstancesPolicy -ceq 'IgnoreNew' -and
        (Test-TaskDuration $settings 'ExecutionTimeLimit' ([TimeSpan]::FromMinutes(15))) -and
        (Test-TaskBoolean $settings 'DisallowStartIfOnBatteries' $true $false) -and
        (Test-TaskBoolean $settings 'StopIfGoingOnBatteries' $true $false) -and
        (Test-TaskBoolean $settings 'StartWhenAvailable' $false $true) -and
        (Test-TaskBoolean $settings 'WakeToRun' $false $false) -and
        (Test-TaskBoolean $settings 'RunOnlyIfIdle' $false $false) -and
        (Test-TaskBoolean $settings 'RunOnlyIfNetworkAvailable' $false $false) -and
        (Test-TaskBoolean $settings 'AllowStartOnDemand' $true $true) -and
        (Test-TaskBoolean $settings 'AllowHardTerminate' $true $true) -and
        !$settings.RestartOnFailure -and !$settings.DeleteExpiredTaskAfter
    )
}
# Legacy v1 tasks have no stored exact initial timestamp. A valid local start
# not more than two minutes in the future preserves the minute cadence;
# unknown/delayed/finite triggers must never be treated as owned.
function Test-OwnedTrigger($trigger, [DateTime]$now) {
    if (!$trigger -or $trigger.LocalName -ne 'TimeTrigger') { return $false }
    $starts = @($trigger.ChildNodes | Where-Object { $_.NodeType -eq 'Element' -and $_.LocalName -eq 'StartBoundary' })
    $repetitions = @($trigger.ChildNodes | Where-Object { $_.NodeType -eq 'Element' -and $_.LocalName -eq 'Repetition' })
    if ($starts.Count -ne 1 -or $repetitions.Count -ne 1) { return $false }
    $text = $starts[0].InnerText.Trim()
    if ($text -cnotmatch '^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,7})?(?:Z|[+-]\d{2}:\d{2})?
    $task = Read-Task
    if (!$task) { return 'missing' }
    [xml]$xml = Export-ScheduledTask -TaskName $name -TaskPath '\'
    $root = $xml.Task
    $exec = @($root.Actions.ChildNodes | Where-Object { $_.NodeType -eq 'Element' })
    $triggers = @($root.Triggers.ChildNodes | Where-Object { $_.NodeType -eq 'Element' })
    $principals = @($root.Principals.ChildNodes | Where-Object { $_.NodeType -eq 'Element' })
    if ($root.RegistrationInfo.Description -cne $marker -or $exec.Count -ne 1 -or $exec[0].LocalName -ne 'Exec' -or
        $exec[0].Command -ine $exe -or $exec[0].Arguments -cne 'automation-tick --json' -or $exec[0].WorkingDirectory -or
        $triggers.Count -ne 1 -or !(Test-OwnedTrigger $triggers[0] (Get-Date)) -or
        $principals.Count -ne 1 -or $principals[0].UserId -ine $sid -or
        $principals[0].LogonType -cne 'InteractiveToken' -or $principals[0].RunLevel -cne 'LeastPrivilege' -or
        !(Test-OwnedSettings $root.Settings)) { return 'conflict' }
    if ((Test-TaskBoolean $root.Settings 'Enabled' $true $false) -or $task.State -eq 'Disabled') { return 'inactive' }
    return 'registered'
}
$state = Read-State
if ($action -eq 'inspect') { $state; return }
if ($state -eq 'conflict') { 'conflict'; return }
if ($action -eq 'disable') {
    if ($state -ne 'missing') { Unregister-ScheduledTask -TaskName $name -TaskPath '\' -Confirm:$false }
    Read-State; return
}
if ($action -ne 'enable') { throw 'Unknown scheduler action' }
if ($state -eq 'registered') { $state; return }
if ($state -eq 'inactive') { Enable-ScheduledTask -TaskName $name -TaskPath '\' | Out-Null; Read-State; return }
$escaped = [Security.SecurityElement]::Escape($exe)
$start = (Get-Date).AddMinutes(1).ToString('yyyy-MM-ddTHH:mm:ss',[Globalization.CultureInfo]::InvariantCulture)
$xml = @"
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>$marker</Description></RegistrationInfo>
<Triggers><TimeTrigger><Repetition><Interval>PT1M</Interval></Repetition><StartBoundary>$start</StartBoundary><Enabled>true</Enabled></TimeTrigger></Triggers>
<Principals><Principal id="Author"><UserId>$sid</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><Enabled>true</Enabled><WakeToRun>false</WakeToRun><ExecutionTimeLimit>PT15M</ExecutionTimeLimit></Settings>
<Actions Context="Author"><Exec><Command>$escaped</Command><Arguments>automation-tick --json</Arguments></Exec></Actions>
</Task>
"@
Register-ScheduledTask -TaskName $name -TaskPath '\' -Xml $xml | Out-Null
Read-State
) { return $false }
    try { $start = [Xml.XmlConvert]::ToDateTime($text,[Xml.XmlDateTimeSerializationMode]::Local) }
    catch { return $false }
    if ($start -gt $now.AddMinutes(2)) { return $false }
    $r = $repetitions[0]
    return (
        (Test-TaskDuration $r 'Interval' ([TimeSpan]::FromMinutes(1))) -and
        !$r.Duration -and (Test-TaskBoolean $r 'StopAtDurationEnd' $false $false) -and
        !$trigger.EndBoundary -and
        (Test-TaskBoolean $trigger 'Enabled' $true $true) -and
        (!$trigger.RandomDelay -or (Test-TaskDuration $trigger 'RandomDelay' ([TimeSpan]::Zero))) -and
        (!$trigger.ExecutionTimeLimit -or (Test-TaskDuration $trigger 'ExecutionTimeLimit' ([TimeSpan]::FromMinutes(15))))
    )
}
function Read-State {
    $task = Read-Task
    if (!$task) { return 'missing' }
    [xml]$xml = Export-ScheduledTask -TaskName $name -TaskPath '\'
    $root = $xml.Task
    $exec = @($root.Actions.ChildNodes | Where-Object { $_.NodeType -eq 'Element' })
    $triggers = @($root.Triggers.ChildNodes | Where-Object { $_.NodeType -eq 'Element' })
    $principals = @($root.Principals.ChildNodes | Where-Object { $_.NodeType -eq 'Element' })
    if ($root.RegistrationInfo.Description -cne $marker -or $exec.Count -ne 1 -or $exec[0].LocalName -ne 'Exec' -or
        $exec[0].Command -ine $exe -or $exec[0].Arguments -cne 'automation-tick --json' -or $exec[0].WorkingDirectory -or
        $triggers.Count -ne 1 -or $triggers[0].LocalName -ne 'TimeTrigger' -or
        !(Test-TaskDuration $triggers[0].Repetition 'Interval' ([TimeSpan]::FromMinutes(1))) -or $triggers[0].Repetition.Duration -or $triggers[0].EndBoundary -or
        !(Test-TaskBoolean $triggers[0] 'Enabled' $true $true) -or $triggers[0].RandomDelay -or
        $principals.Count -ne 1 -or $principals[0].UserId -ine $sid -or
        $principals[0].LogonType -cne 'InteractiveToken' -or $principals[0].RunLevel -cne 'LeastPrivilege' -or
        !(Test-OwnedSettings $root.Settings)) { return 'conflict' }
    if ((Test-TaskBoolean $root.Settings 'Enabled' $true $false) -or $task.State -eq 'Disabled') { return 'inactive' }
    return 'registered'
}
$state = Read-State
if ($action -eq 'inspect') { $state; return }
if ($state -eq 'conflict') { 'conflict'; return }
if ($action -eq 'disable') {
    if ($state -ne 'missing') { Unregister-ScheduledTask -TaskName $name -TaskPath '\' -Confirm:$false }
    Read-State; return
}
if ($action -ne 'enable') { throw 'Unknown scheduler action' }
if ($state -eq 'registered') { $state; return }
if ($state -eq 'inactive') { Enable-ScheduledTask -TaskName $name -TaskPath '\' | Out-Null; Read-State; return }
$escaped = [Security.SecurityElement]::Escape($exe)
$start = (Get-Date).AddMinutes(1).ToString('yyyy-MM-ddTHH:mm:ss',[Globalization.CultureInfo]::InvariantCulture)
$xml = @"
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>$marker</Description></RegistrationInfo>
<Triggers><TimeTrigger><Repetition><Interval>PT1M</Interval></Repetition><StartBoundary>$start</StartBoundary><Enabled>true</Enabled></TimeTrigger></Triggers>
<Principals><Principal id="Author"><UserId>$sid</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><Enabled>true</Enabled><WakeToRun>false</WakeToRun><ExecutionTimeLimit>PT15M</ExecutionTimeLimit></Settings>
<Actions Context="Author"><Exec><Command>$escaped</Command><Arguments>automation-tick --json</Arguments></Exec></Actions>
</Task>
"@
Register-ScheduledTask -TaskName $name -TaskPath '\' -Xml $xml | Out-Null
Read-State
