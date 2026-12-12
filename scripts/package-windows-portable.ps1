param(
    [Parameter(Mandatory=$true)]
    [ValidateSet('x86_64-pc-windows-msvc','aarch64-pc-windows-msvc')]
    [string]$Target,
    [string]$Repository = $env:GITHUB_REPOSITORY,
    [switch]$VerifyCli,
    [switch]$BuildOnly,
    [string]$BinaryDirectory,
    [string]$OutputDirectory,
    [string]$ExpectedGuiSha256,
    [string]$ExpectedCliSha256
)
$ErrorActionPreference = 'Stop'
if ($Repository -notmatch '^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$') {
    throw 'Set -Repository to the GitHub owner/repository used to build this package.'
}
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Push-Location -LiteralPath $root
$previousRepository = $env:GITHUB_REPOSITORY
try {
    $env:GITHUB_REPOSITORY = $Repository
    if ($BuildOnly -and ($BinaryDirectory -or $VerifyCli -or $OutputDirectory)) { throw "BuildOnly cannot be combined with packaging options." }
    if ($BinaryDirectory -and (!$OutputDirectory -or $ExpectedGuiSha256 -cnotmatch "^[a-f0-9]{64}$" -or $ExpectedCliSha256 -cnotmatch "^[a-f0-9]{64}$")) { throw "Packaging prebuilt binaries requires independent digest proof and output directory." }
    $bin = if ($BinaryDirectory) { (Resolve-Path -LiteralPath $BinaryDirectory).Path } else { Join-Path $root "src-tauri\target\$Target\release" }
    $gui = Join-Path $bin 'updainium.exe'
    $cli = Join-Path $bin 'updainium-cli.exe'
    if (!$BinaryDirectory) {
        # Cached dependencies are useful; stale top-level binaries are not valid
        # evidence of a successful build of this exact portable configuration.
        foreach ($path in @($gui,$cli)) {
            if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force -ErrorAction Stop }
        }
        & npm.cmd run tauri -- build --no-bundle --target $Target --config src-tauri/tauri.portable.conf.json
        if ($LASTEXITCODE -ne 0) { throw "Portable build failed for $Target (exit $LASTEXITCODE)." }
    }
    foreach ($path in @($gui,$cli)) {
        if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Required portable binary is missing: $path" }
    }
    if ($BuildOnly) { return }
    if ($BinaryDirectory) {
        if ((Get-FileHash -LiteralPath $gui -Algorithm SHA256).Hash.ToLowerInvariant() -cne $ExpectedGuiSha256 -or (Get-FileHash -LiteralPath $cli -Algorithm SHA256).Hash.ToLowerInvariant() -cne $ExpectedCliSha256) { throw "Prebuilt binaries differ from the verified build." }
    }
    $version = (Get-Content -LiteralPath 'src-tauri/tauri.conf.json' -Raw | ConvertFrom-Json).version
    $arch = if ($Target.StartsWith('aarch64')) { 'arm64' } else { 'x64' }
    $out = if ($OutputDirectory) { [IO.Path]::GetFullPath($OutputDirectory) } else { Join-Path $bin 'bundle\portable' }
    [IO.Directory]::CreateDirectory($out) | Out-Null
    $archive = Join-Path $out "Updainium_$($version)_$($arch)_portable.zip"
    $stage = Join-Path ([IO.Path]::GetTempPath()) ('updainium-package-' + [Guid]::NewGuid().ToString('N'))
    [IO.Directory]::CreateDirectory($stage) | Out-Null
    try {
        $marker = Join-Path $stage 'updainium.portable'
        $identity = @{ schema = 1; sourceUrl = "https://github.com/$Repository" } | ConvertTo-Json -Compress
        [IO.File]::WriteAllText($marker, $identity, [Text.UTF8Encoding]::new($false))
        Add-Type -AssemblyName System.IO.Compression
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $candidate = Join-Path $stage 'package.zip'
        $zip = [IO.Compression.ZipFile]::Open($candidate,[IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($path in @($gui,$cli,$marker)) {
                $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$path,[IO.Path]::GetFileName($path))
            }
        } finally { $zip.Dispose() }
        $zip = [IO.Compression.ZipFile]::OpenRead($candidate)
        try {
            $expected = @('updainium.exe', 'updainium-cli.exe', 'updainium.portable')
            $actual = @($zip.Entries | ForEach-Object { $_.FullName })
            if ($actual.Count -ne $expected.Count -or @(Compare-Object $actual $expected).Count -ne 0) {
                throw 'Portable package does not contain exactly the expected files.'
            }
        } finally { $zip.Dispose() }
        $extracted = Join-Path $stage 'extracted'
        [IO.Compression.ZipFile]::ExtractToDirectory($candidate,$extracted)
        foreach ($path in @($gui,$cli,$marker)) {
            $unpacked = Join-Path $extracted ([IO.Path]::GetFileName($path))
            if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -cne (Get-FileHash -LiteralPath $unpacked -Algorithm SHA256).Hash) {
                throw "Portable archive content does not match the freshly built file: $path"
            }
        }
        if ($VerifyCli) {
            $identity = Get-Content -LiteralPath (Join-Path $extracted 'updainium.portable') -Raw | ConvertFrom-Json
            if ($identity.schema -ne 1 -or $identity.sourceUrl -cne "https://github.com/$Repository") { throw 'Incorrect portable repository identity.' }
            $previousConfig = $env:UPDAINIUM_CONFIG_DIR
            try {
                $env:UPDAINIUM_CONFIG_DIR = $null
                $result = & (Join-Path $extracted 'updainium-cli.exe') list --json
                if ($LASTEXITCODE -ne 0 -or ($result | ConvertFrom-Json).state -ne 'missing' -or
                    (Test-Path -LiteralPath (Join-Path $extracted 'app-data'))) {
                    throw 'Extracted portable package did not resolve its own empty catalog without writing data.'
                }
                & node.exe scripts/verify-cli.mjs (Join-Path $extracted 'updainium-cli.exe')
                if ($LASTEXITCODE -ne 0) { throw 'Extracted portable CLI contract failed.' }
            } finally { $env:UPDAINIUM_CONFIG_DIR = $previousConfig }
        }
        [IO.File]::Copy($candidate,$archive,$true)
        Write-Output "Verified portable ZIP: $archive"
    } finally { Remove-Item -LiteralPath $stage -Recurse -Force }
} finally { $env:GITHUB_REPOSITORY = $previousRepository; Pop-Location }
