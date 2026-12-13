param([Parameter(Mandatory=$true)][string]$CliPath)
$ErrorActionPreference = 'Stop'
# Windows PowerShell must use its own built-in modules, not a parent pwsh module path.
$env:PSModulePath = [IO.Path]::Combine($PSHOME, 'Modules')
$cli = (Resolve-Path -LiteralPath $CliPath).Path
$dir = Join-Path ([IO.Path]::GetTempPath()) ('updainium-external-test-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($dir) | Out-Null
$previousConfig = $env:UPDAINIUM_CONFIG_DIR
$previousGui = $env:UPDAINIUM_GUI
$previousCapture = $env:UPDAINIUM_TEST_CAPTURE
function Assert([bool]$condition,[string]$message) { if (!$condition) { throw $message } }
function Read-Cli([string[]]$arguments) {
    $result = & $cli @arguments
    Assert ($LASTEXITCODE -eq 0) "CLI returned $LASTEXITCODE"
    return ($result | Out-String | ConvertFrom-Json)
}
try {
    # Exercise the actual extracted package before using isolated synthetic catalogs.
    $packageRoot = [IO.Path]::GetDirectoryName($cli)
    $packageData = Join-Path $packageRoot 'app-data'
    $marker = Join-Path $packageRoot 'updainium.portable'
    Assert (Test-Path -LiteralPath $marker -PathType Leaf) 'Extracted portable identity is missing'
    Assert (!(Test-Path -LiteralPath $packageData)) 'Extracted package unexpectedly contains local data'
    $env:UPDAINIUM_CONFIG_DIR = $null
    $empty = Read-Cli @('list','--json')
    Assert ($empty.state -ceq 'missing' -and @($empty.apps).Count -eq 0) 'Extracted package did not resolve its own empty catalog'
    Assert (!(Test-Path -LiteralPath $packageData)) 'Read-only extracted package query created app-data'
    # Verify the actual downloadable CLI, not an optional packaging-only probe.
    $notices = (& $cli --licenses | Out-String).Trim()
    Assert ($LASTEXITCODE -eq 0 -and $notices.StartsWith('UPDAINIUM-RELEASE-NOTICES-V1') -and $notices.EndsWith('END UPDAINIUM-RELEASE-NOTICES-V1')) 'Packaged CLI lacks complete offline license evidence'
    Assert ($notices.Contains('GNU GENERAL PUBLIC LICENSE') -and $notices.Contains('Mozilla Public License Version 2.0') -and $notices.Contains('SIL OPEN FONT LICENSE')) 'Missing required project, WASM or font license text'
    Assert (!(Test-Path -LiteralPath $packageData)) 'Offline license read created app-data'
    $env:UPDAINIUM_CONFIG_DIR = $dir
    $stderr = Join-Path $dir 'manager-stderr.txt'
    $cap = Read-Cli @('capabilities','--json')
    Assert ($cap.apiVersion -eq 1) 'Incorrect API version'
    $expectedVersion = (Get-Content -LiteralPath (Join-Path $PSScriptRoot '../package.json') -Raw | ConvertFrom-Json).version
    $version = (& $cli --version | Out-String).Trim()
    Assert ($LASTEXITCODE -eq 0 -and $version -ceq $expectedVersion -and $cap.appVersion -ceq $expectedVersion) 'CLI version differs from candidate manifests'
    Assert ($cap.portable -eq $true -and ($cap.portableFormats -join ',') -ceq 'zip,standalone-exe') 'Incorrect Windows portable capability contract'
    Assert ($cap.liveCheck.command -ceq 'check' -and $cap.liveCheck.installs -eq $false -and ($cap.liveCheck.scopes -join ',') -ceq 'all,favorites,id' -and $cap.automationTick.requiresOwnedScheduler -eq $true) 'Incorrect headless execution capability contract'
    foreach ($verb in @('licenses','managers','history','manager-search-many','manager-check-update')) { Assert ($cap.readOnly -ccontains $verb) "Missing read-only command: $verb" }
    foreach ($verb in @('release-history','release-review','queue-review','queue-pause','queue-resume','queue-cancel','queue-skip','migration-review')) { Assert ($cap.interactive -ccontains $verb) "Missing interactive command: $verb" }
    foreach ($verb in @('queue-pause','queue-resume','queue-cancel','queue-skip')) { Assert ($cap.requiresConfirmation -ccontains $verb) "Missing confirmation policy: $verb" }
    $managerList = Read-Cli @('managers','--json')
    Assert ($managerList.managerContractVersion -eq 1 -and @($managerList.managers).Count -gt 0 -and @($managerList.managers | Where-Object { $_.enabled -ne $false }).Count -eq 0) 'Missing or unexpectedly enabled native manager contract'
    $manager = @($managerList.managers | Where-Object { $_.platformSupported -eq $true }) | Select-Object -First 1
    Assert ($null -ne $manager) 'No Windows manager contract found'
    Assert ((Read-Cli @('history','--json')).state -ceq 'missing') 'Missing history not reported'
    $oldErrorPreference = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        $managerResult = & $cli manager-installed $manager.id 2>$stderr
        $managerExit = $LASTEXITCODE
        Assert ((Get-Content -LiteralPath $stderr -Raw) -match 'read-only') 'Live manager denial did not identify the read-only override'
        Assert ($managerExit -eq 4 -and -not (($managerResult | Out-String).Trim())) 'Read-only override admitted a live manager query'
        foreach ($queryArgs in @(@('manager-search-many','winget,scoop','curl'),@('package-search-many','winget,scoop','curl','--json'),@('manager-check-update','ext-test','source','user','app'),@('package-update','ext-test','source','user','app','--json'))) {
            $queryResult = & $cli @queryArgs 2>$stderr
            $queryExit = $LASTEXITCODE
            Assert ($queryExit -eq 4 -and -not (($queryResult | Out-String).Trim())) 'New live query accepted a read-only override'
            Assert ((Get-Content -LiteralPath $stderr -Raw) -match 'read-only') 'Missing override denial diagnostic'
        }
        foreach ($argsToReject in @(@('queue-pause','--id','app'),@('queue-skip'),@('migration-review','--id','../bad'),@('manager-search-many','winget,winget','curl'),@('package-update','ext-test','source','user','app','--force'))) {
            $null = & $cli @argsToReject 2>$null
            Assert ($LASTEXITCODE -eq 2) 'Malformed queue or migration command accepted'
        }
    } finally { $ErrorActionPreference = $oldErrorPreference }
    $empty = Read-Cli @('list','--json')
    Assert ($empty.state -ceq 'missing' -and @($empty.apps).Count -eq 0) 'Missing catalog not reported'
    $aliasSource = Join-Path $dir 'alias-source.exe'
    [IO.File]::Copy($cli,$aliasSource)
    $alias = Join-Path $dir 'cli-alias.exe'
    New-Item -ItemType HardLink -Path $alias -Target $aliasSource | Out-Null
    $env:UPDAINIUM_GUI = $alias
    $previousErrorPreference = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        $null = & $aliasSource open 2>$null
        $aliasExit = $LASTEXITCODE
    } finally { $ErrorActionPreference = $previousErrorPreference }
    Assert ($aliasExit -eq 3) 'CLI must reject a hard-linked alias of itself'
    $env:UPDAINIUM_GUI = $previousGui
    $denied = & $cli check --all --json
    Assert ($LASTEXITCODE -eq 4 -and ($denied | ConvertFrom-Json).reason -eq 'read-only-override') 'Live check accepted a read-only config override'
    Assert (!(Test-Path -LiteralPath (Join-Path $dir 'settings.json'))) 'Denied live check created a catalog'
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $settings = @{
        version = 1; sources = @(@{
            id = 'test-id'; repo = 'github.com/example/app'; url = 'https://github.com/example/app'
            version = 'v2'; portableDirectory = 'C:\private-folder'; assetUrl = 'https://example.com/secret-token'
            launchEnvironment = 'TOKEN=secret-token'
            externalStatus = @{installedVersion='v1';latestVersion='v2';releaseCheckedAt=$now;installedCheckedAt=$now;releaseSucceeded=$true;updateState='update-available'}
        })
        plugins = @{ nativeManagers = @($manager.id) }
        operationHistory = @(@{id='event-1';sourceId='test-id';operation='update';outcome='reconciliation-required';at=$now;sourceRef='private.example/secret-token';from='v1';to='v2';errorCode='conflict'})
    } | ConvertTo-Json -Depth 8
    [IO.File]::WriteAllText((Join-Path $dir 'settings.json'),$settings,[Text.UTF8Encoding]::new($false))
    $data = Read-Cli @('updates','--json')
    Assert ($data.updateCount -eq 1 -and $data.apps[0].id -eq 'test-id') 'Unexpected update JSON'
    $json = ConvertTo-Json $data -Depth 8
    Assert ($json -notmatch 'secret-token|private-folder') 'Private data escaped the whitelist'
    Assert ((Read-Cli @('status','--json')).apps.Count -eq 0) 'Status should contain counts only'
    $history = Read-Cli @('history','--id','test-id','--json')
    Assert (@($history.history).Count -eq 1 -and $history.history[0].outcome -ceq 'reconciliation-required') 'Unexpected history projection'
    Assert ((ConvertTo-Json $history -Depth 8) -notmatch 'secret-token|private-folder') 'Private history data escaped the whitelist'
    Assert (@((Read-Cli @('history','--id','other','--json')).history).Count -eq 0) 'History ID filter ignored'
    $oldErrorPreference = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        $managerResult = & $cli manager-installed $manager.id 2>$stderr
        $managerExit = $LASTEXITCODE
        Assert ((Get-Content -LiteralPath $stderr -Raw) -match 'read-only') 'Live manager denial did not identify the read-only override'
        Assert ($managerExit -eq 4 -and -not (($managerResult | Out-String).Trim())) 'Imported manager preference granted live query authority'
    } finally { $ErrorActionPreference = $oldErrorPreference }
    $portable = Join-Path $dir 'portable copy'
    [IO.Directory]::CreateDirectory($portable) | Out-Null
    $portableCli = Join-Path $portable 'updainium-cli.exe'
    [IO.File]::Copy($cli, $portableCli)
    [IO.File]::WriteAllText((Join-Path $portable 'updainium.portable'), '1')
    $env:UPDAINIUM_CONFIG_DIR = $null
    $result = & $portableCli list --json
    Assert ($LASTEXITCODE -eq 0 -and ($result | ConvertFrom-Json).state -eq 'missing') 'Portable CLI reads the installed catalog before first launch'
    Assert (!(Test-Path -LiteralPath (Join-Path $portable 'app-data'))) 'Read-only portable query created data'
    [IO.Directory]::CreateDirectory((Join-Path $portable 'app-data')) | Out-Null
    [IO.File]::WriteAllText((Join-Path $portable 'app-data\settings.json'),$settings,[Text.UTF8Encoding]::new($false))
    $result = & $portableCli list --json
    Assert ($LASTEXITCODE -eq 0 -and ($result | ConvertFrom-Json).apps[0].id -eq 'test-id') 'Portable catalog was not discovered'
    $env:UPDAINIUM_CONFIG_DIR = $dir
    # Verify direct executable forwarding, including Unicode and reserved URI characters.
    $stub = Join-Path $dir 'stub.exe'
    Add-Type -TypeDefinition @'
using System;
using System.IO;
public static class Stub {
    public static void Main(string[] args) {
        var path = Environment.GetEnvironmentVariable("UPDAINIUM_TEST_CAPTURE");
        File.WriteAllText(path + ".tmp", args.Length == 1 ? args[0] : "invalid-argc");
        File.Move(path + ".tmp", path);
    }
}
'@ -Language CSharp -OutputAssembly $stub -OutputType ConsoleApplication
    $capture = Join-Path $dir 'capture.txt'
    $env:UPDAINIUM_GUI = $stub
    $env:UPDAINIUM_TEST_CAPTURE = $capture
    $query = ([string][char]0x0442) + ' space + &'
    $delivery = & $cli search $query
    $deliveryExit = $LASTEXITCODE
    $deliveryStatus = $delivery | ConvertFrom-Json
    Assert ($deliveryExit -eq 5 -and $deliveryStatus.delivery -ceq 'dispatched-unconfirmed' -and $deliveryStatus.operationCompleted -eq $false) "Override dispatch must report unconfirmed delivery (exit $deliveryExit): $delivery"
    for ($i=0; $i -lt 100 -and !(Test-Path -LiteralPath $capture); $i++) { Start-Sleep -Milliseconds 50 }
    Assert (Test-Path -LiteralPath $capture) 'GUI stub was not invoked'
    $uri = [IO.File]::ReadAllText($capture)
    Assert ($uri.StartsWith('updainium://action/search?q=')) 'Incorrect forwarded URI'
    $decoded = [Uri]::UnescapeDataString(($uri.Split('?',2)[1].Substring(2)).Replace('+',' '))
    Assert ($decoded -ceq $query) 'Unicode or special characters lost during forwarding'
    Write-Output 'External CLI contract checks passed.'
} finally {
    $env:UPDAINIUM_CONFIG_DIR = $previousConfig
    $env:UPDAINIUM_GUI = $previousGui
    $env:UPDAINIUM_TEST_CAPTURE = $previousCapture
    Remove-Item -LiteralPath $dir -Recurse -Force
}
exit 0
