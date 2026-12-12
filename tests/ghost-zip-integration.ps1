param(
    [Parameter(Mandatory=$true)][string]$ExtractorPath,
    [string]$ArchivePath
)
$ErrorActionPreference = 'Stop'
$extractor = (Resolve-Path -LiteralPath $ExtractorPath).Path
$expected = '20e0793e19f972055b272183c895fd2cd034aea8583d8c147b49ed0086f7b568'
$url = 'https://github.com/XiaoYouChR/Ghost-Downloader-3/releases/download/v4.6.6/Ghost-Downloader-v4.6.6-Windows-x86_64.zip'
$root = Join-Path ([IO.Path]::GetTempPath()) ('updainium-ghost-zip-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($root) | Out-Null
$names = @('UPDAINIUM_ZIP_ARCHIVE','UPDAINIUM_ZIP_STAGE','UPDAINIUM_ZIP_SHA256')
$saved = @{}
foreach ($name in $names) { $saved[$name] = [Environment]::GetEnvironmentVariable($name,'Process') }
try {
    if ($ArchivePath) { $archive = (Resolve-Path -LiteralPath $ArchivePath).Path }
    else {
        $archive = Join-Path $root 'ghost.zip'
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $archive -TimeoutSec 120
    }
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $expected) { throw 'Ghost fixture SHA-256 mismatch.' }
    $stage = Join-Path $root 'stage'
    [IO.Directory]::CreateDirectory($stage) | Out-Null
    $env:UPDAINIUM_ZIP_ARCHIVE = $archive
    $env:UPDAINIUM_ZIP_STAGE = $stage
    $env:UPDAINIUM_ZIP_SHA256 = $expected
    $process = Start-Process -FilePath $extractor -ArgumentList '--internal-extract-zip' -PassThru
    if (!$process.WaitForExit(90000)) { $process.Kill(); $process.WaitForExit(); throw 'Native Ghost ZIP extraction timed out.' }
    if ($process.ExitCode -ne 0) { throw "Native Ghost ZIP extraction failed: $($process.ExitCode)" }
    $files = @(Get-ChildItem -LiteralPath $stage -File -Recurse -Force)
    if (!$files.Count -or !@($files | Where-Object { $_.Extension -eq '.exe' }).Count) { throw 'Expected extracted Windows program files.' }
    Write-Output "Ghost v4.6.6 ZIP verified and extracted ($($files.Count) files); no downloaded executable was launched."
} finally {
    foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name,$saved[$name],'Process') }
    Remove-Item -LiteralPath $root -Recurse -Force
}
