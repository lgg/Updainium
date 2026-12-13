# Synthetic XML only: never register, enable or remove a real task.
$ErrorActionPreference = 'Stop'
$source = Join-Path $PSScriptRoot '../src-tauri/src/os_scheduler/windows.ps1'
$tokens = $null; $errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$errors)
if ($errors.Count) { throw ($errors | Out-String) }
foreach ($name in @('Test-TaskBoolean','Test-TaskDuration','Test-OwnedSettings','Test-OwnedTrigger')) {
    $definition = $ast.Find({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $name },$true)
    if (!$definition) { throw "Missing $name" }
    . ([scriptblock]::Create($definition.Extent.Text))
}
$valid = '<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><ExecutionTimeLimit>PT15M</ExecutionTimeLimit><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><WakeToRun>false</WakeToRun></Settings>'
function Assert-Policy([string]$raw,[bool]$expected) {
    [xml]$doc = $raw
    if ((Test-OwnedSettings $doc.Settings) -ne $expected) { throw "Unexpected task policy: $raw" }
}
Assert-Policy $valid $true
Assert-Policy ($valid.Replace('PT15M','PT900S').Replace('>false<','>0<').Replace('>true<','>1<')) $true
Assert-Policy ($valid.Replace('<WakeToRun>false</WakeToRun>','')) $true
Assert-Policy ($valid.Replace('PT15M','PT0S')) $false
Assert-Policy ($valid.Replace('PT15M','invalid')) $false
Assert-Policy ($valid.Replace('<ExecutionTimeLimit>PT15M</ExecutionTimeLimit>','')) $false
Assert-Policy ($valid.Replace('<DisallowStartIfOnBatteries>false','<DisallowStartIfOnBatteries>true')) $false
Assert-Policy ($valid.Replace('<StopIfGoingOnBatteries>false','<StopIfGoingOnBatteries>true')) $false
Assert-Policy ($valid.Replace('<StartWhenAvailable>true','<StartWhenAvailable>false')) $false
Assert-Policy ($valid.Replace('<StartWhenAvailable>true</StartWhenAvailable>','')) $false
Assert-Policy ($valid.Replace('<WakeToRun>false','<WakeToRun>true')) $false
Assert-Policy ($valid.Replace('</Settings>','<RunOnlyIfIdle>true</RunOnlyIfIdle></Settings>')) $false
Assert-Policy ($valid.Replace('</Settings>','<RestartOnFailure><Interval>PT1M</Interval><Count>2</Count></RestartOnFailure></Settings>')) $false
$now = [DateTime]::new(2026,12,13,12,0,0)
$trigger = '<TimeTrigger><Repetition><Interval>PT1M</Interval></Repetition><StartBoundary>2026-12-13T12:01:00</StartBoundary><Enabled>true</Enabled></TimeTrigger>'
function Assert-Trigger([string]$raw,[bool]$expected) {
    [xml]$doc = $raw
    if ((Test-OwnedTrigger $doc.TimeTrigger $now) -ne $expected) { throw "Unexpected trigger policy: $raw" }
}
Assert-Trigger $trigger $true
Assert-Trigger ($trigger.Replace('PT1M','PT60S')) $true
Assert-Trigger ($trigger.Replace('12:01:00','13:01:00')) $false
Assert-Trigger ($trigger.Replace('2026-12-13T12:01:00','2026-02-31T12:01:00')) $false
Assert-Trigger ($trigger.Replace('<StartBoundary>2026-12-13T12:01:00</StartBoundary>','')) $false
Assert-Trigger ($trigger.Replace('</Repetition>','<Duration>PT1H</Duration></Repetition>')) $false
Assert-Trigger ($trigger.Replace('</Repetition>','<StopAtDurationEnd>true</StopAtDurationEnd></Repetition>')) $false
Assert-Trigger ($trigger.Replace('</TimeTrigger>','<RandomDelay>PT1H</RandomDelay></TimeTrigger>')) $false
Assert-Trigger ($trigger.Replace('</TimeTrigger>','<ExecutionTimeLimit>PT0S</ExecutionTimeLimit></TimeTrigger>')) $false
'22 scheduler policy fixtures passed'
