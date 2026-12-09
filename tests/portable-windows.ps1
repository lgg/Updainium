$ErrorActionPreference = 'Stop'
$root = Join-Path ([IO.Path]::GetTempPath()) ('updainium-portable-test-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($root) | Out-Null
$script = [IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\src-tauri\src\portable.ps1'))
$directory = Join-Path $root 'App'
$sourceId = 'portable-test'
function Assert([bool]$condition, [string]$message) { if (!$condition) { throw $message } }
function New-Zip([string]$name, [hashtable]$entries) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $path = Join-Path $root $name
    $zip = [IO.Compression.ZipFile]::Open($path, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($key in $entries.Keys) {
            $entry = $zip.CreateEntry($key)
            $writer = [IO.StreamWriter]::new($entry.Open())
            try { $writer.Write([string]$entries[$key]) } finally { $writer.Dispose() }
        }
    } finally { $zip.Dispose() }
    return $path
}
function Run-Operation([string]$operation, [string]$archive = '', [string]$version = '', [string]$target = $directory, [bool]$shouldFail = $false) {
    $sha = if ($archive) { (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash } else { '' }
    $env:UPDAINIUM_PORTABLE_INPUT = @{ operation = $operation; directory = $target; sourceId = $sourceId; archive = $archive; version = $version; sha256 = $sha; executable = 'App.exe' } | ConvertTo-Json -Compress
    $env:UPDAINIUM_PORTABLE_SCRIPT = $script
    $old = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $output = & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command '& ([scriptblock]::Create($env:UPDAINIUM_PORTABLE_SCRIPT))' 2>&1
        $code = $LASTEXITCODE
    } finally { $ErrorActionPreference = $old }
    if ($shouldFail) { Assert ($code -ne 0) "Expected $operation to fail"; return }
    Assert ($code -eq 0) "Operation $operation failed: $output"
    return ($output | Out-String | ConvertFrom-Json)
}
try {
    $v1 = New-Zip 'v1.zip' @{ 'App/App.exe' = 'version 1'; 'App/obsolete.txt' = 'old'; 'App/config.ini' = 'default' }
    $v2 = New-Zip 'v2.zip' @{ 'App.exe' = 'version 2'; 'config.ini' = 'default' }
    $state = Run-Operation install $v1 'v1'
    Assert ($state.version -eq 'v1') 'Initial version was not saved'
    Assert ((Get-Content (Join-Path $directory 'App.exe') -Raw) -eq 'version 1') 'Wrapper folder was not flattened'
    Set-Content -LiteralPath (Join-Path $directory 'user.txt') -Value 'user data'
    $state = Run-Operation install $v2 'v2'
    Assert ($state.version -eq 'v2' -and $state.rollback) 'Update or backup failed'
    Assert (!(Test-Path (Join-Path $directory 'obsolete.txt'))) 'Obsolete package file was not removed'
    Assert (Test-Path (Join-Path $directory 'user.txt')) 'User data disappeared'
    $state = Run-Operation rollback
    Assert ($state.version -eq 'v1') 'Rollback failed'
    Assert (Test-Path (Join-Path $directory 'obsolete.txt')) 'Previous files were not restored'
    Set-Content -LiteralPath (Join-Path $directory 'config.ini') -Value 'my settings'
    Run-Operation install $v2 'v2' $directory $true
    Assert ((Run-Operation status).version -eq 'v1') 'Failed update changed the installed version'
    Assert ((Get-Content (Join-Path $directory 'config.ini') -Raw).Trim() -eq 'my settings') 'Failed update overwrote user settings'
    $bad = New-Zip 'bad.zip' @{ '../escape.txt' = 'bad'; 'App.exe' = 'bad' }
    Run-Operation install $bad 'bad' $directory $true
    Assert (!(Test-Path (Join-Path $root 'escape.txt'))) 'ZIP traversal escaped the staging folder'
    $foreign = Join-Path $root 'Foreign'
    [IO.Directory]::CreateDirectory($foreign) | Out-Null
    Set-Content -LiteralPath (Join-Path $foreign 'keep.txt') -Value 'keep'
    Run-Operation install $v2 'v2' $foreign $true
    Assert (Test-Path (Join-Path $foreign 'keep.txt')) 'Foreign folder was modified'
    $state = Run-Operation uninstall
    Assert (!$state.version) 'Uninstalled version still detected'
    Assert (Test-Path (Join-Path $directory 'user.txt')) 'Uninstall deleted user data'
    Assert (Test-Path (Join-Path $directory 'config.ini')) 'Uninstall deleted modified package data'
    Write-Output 'Portable integration checks passed.'
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
    Remove-Item Env:UPDAINIUM_PORTABLE_INPUT -ErrorAction SilentlyContinue
    Remove-Item Env:UPDAINIUM_PORTABLE_SCRIPT -ErrorAction SilentlyContinue
}
