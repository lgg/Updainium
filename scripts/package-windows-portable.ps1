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
    $arch = if ($Target.StartsWith('aarch64')) { 'arm64' } else { 'x64' }
    $version = [string]((Get-Content -LiteralPath (Join-Path $root 'package.json') -Raw | ConvertFrom-Json).version)
    if ($version -cnotmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$') { throw 'Portable package requires an exact stable version.' }
    $expectedMachine = if ($arch -eq 'arm64') { 0xAA64 } else { 0x8664 }
    foreach ($path in @($gui,$cli)) {
        $role = if ($path -eq $gui) { 'gui' } else { 'cli' }
        $expectedIdentity = [Text.Encoding]::ASCII.GetBytes("UPDAINIUM-BINARY-V1|$role|$version|END" + [char]0)
        $stream=[IO.File]::Open($path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
        $reader=[IO.BinaryReader]::new($stream)
        try {
            if ($stream.Length -lt 64 -or $stream.Length -gt 2GB -or $reader.ReadUInt16() -ne 0x5A4D) { throw 'Invalid portable PE header.' }
            $stream.Position=60; $offset=$reader.ReadUInt32()
            if ($offset -lt 64 -or $offset -gt 1MB -or [long]$offset+26 -gt $stream.Length) { throw 'Invalid portable PE offset.' }
            $stream.Position=$offset
            if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $expectedMachine) { throw 'Portable binary architecture differs from selected target.' }
            $sections=$reader.ReadUInt16()
            $stream.Position=[long]$offset+20; $optional=$reader.ReadUInt16()
            $stream.Position=[long]$offset+24
            if ($reader.ReadUInt16() -ne 0x20B -or $sections -lt 1 -or $sections -gt 96 -or $optional -lt 112 -or $optional -gt 4096) { throw 'Invalid PE32+ section layout.' }
            $table=[long]$offset+24+$optional; $end=$table+40*[long]$sections
            if ($end -gt $stream.Length) { throw 'Truncated portable section table.' }
            $found=$false
            for($i=0;$i -lt $sections;$i++){
                $stream.Position=$table+40*[long]$i
                $name=$reader.ReadBytes(8)
                if([BitConverter]::ToString($name) -cne '2E-75-70-64-69-64-00-00'){continue}
                $virtual=$reader.ReadUInt32();$null=$reader.ReadUInt32();$size=$reader.ReadUInt32();$start=$reader.ReadUInt32()
                if($found -or $virtual -ne $expectedIdentity.Length -or $size -lt $virtual -or $size -gt 4096 -or $start -lt $end -or [long]$start+$size -gt $stream.Length){throw 'Invalid embedded portable build identity.'}
                $stream.Position=$start;$data=$reader.ReadBytes([int]$size)
                if($data.Length -ne $size){throw 'Truncated portable identity.'}
                for($j=0;$j -lt $data.Length;$j++){
                    $expectedByte=if($j -lt $expectedIdentity.Length){$expectedIdentity[$j]}else{0}
                    if($data[$j] -ne $expectedByte){throw "Wrong independently embedded $role version or identity."}
                }
                $found=$true
            }
            if(!$found){throw "Missing independently embedded $role identity."}
        } finally { $reader.Dispose() }
    }
    $out = if ($OutputDirectory) { [IO.Path]::GetFullPath($OutputDirectory) } else { Join-Path $bin 'bundle\portable' }
    [IO.Directory]::CreateDirectory($out) | Out-Null
    $archive = Join-Path $out "Updainium_$($arch)_portable.zip"
    $stage = Join-Path ([IO.Path]::GetTempPath()) ('updainium-package-' + [Guid]::NewGuid().ToString('N'))
    [IO.Directory]::CreateDirectory($stage) | Out-Null
    try {
        $marker = Join-Path $stage 'updainium.portable'
        $identity = @{ schema = 1; sourceUrl = "https://github.com/$Repository"; version = $version; architecture = $arch } | ConvertTo-Json -Compress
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
        $identity = Get-Content -LiteralPath (Join-Path $extracted 'updainium.portable') -Raw | ConvertFrom-Json
        if ($identity.schema -ne 1 -or $identity.sourceUrl -cne "https://github.com/$Repository" -or $identity.version -cne $version -or $identity.architecture -cne $arch) { throw 'Incorrect portable repository identity.' }
        if ($VerifyCli) {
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
