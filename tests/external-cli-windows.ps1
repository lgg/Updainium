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
    $env:UPDAINIUM_CONFIG_DIR = $dir
    $cap = Read-Cli @('capabilities','--json')
    Assert ($cap.apiVersion -eq 1) 'Incorrect API version'
    Assert ((Read-Cli @('list','--json')).state -eq 'missing') 'Missing catalog not reported'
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
    } | ConvertTo-Json -Depth 8
    [IO.File]::WriteAllText((Join-Path $dir 'settings.json'),$settings,[Text.UTF8Encoding]::new($false))
    $data = Read-Cli @('updates','--json')
    Assert ($data.updateCount -eq 1 -and $data.apps[0].id -eq 'test-id') 'Unexpected update JSON'
    $json = ConvertTo-Json $data -Depth 8
    Assert ($json -notmatch 'secret-token|private-folder') 'Private data escaped the whitelist'
    Assert ((Read-Cli @('status','--json')).apps.Count -eq 0) 'Status should contain counts only'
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
