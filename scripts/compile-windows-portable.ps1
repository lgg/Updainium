param(
    [Parameter(Mandatory=$true)]
    [ValidateSet('x86_64-pc-windows-msvc','aarch64-pc-windows-msvc')]
    [string]$Target,
    [string]$Repository = $env:GITHUB_REPOSITORY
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
    $bin = Join-Path $root "src-tauri\target\$Target\release"
    $paths = @((Join-Path $bin 'updainium.exe'),(Join-Path $bin 'updainium-cli.exe'))
    foreach($path in $paths) {
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force -ErrorAction Stop }
    }
    & npm.cmd run tauri -- build --no-bundle --target $Target --config src-tauri/tauri.portable.conf.json
    if ($LASTEXITCODE -ne 0) { throw "Portable build failed for $Target (exit $LASTEXITCODE)." }
    foreach ($path in $paths) {
        if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Required portable binary is missing: $path" }
    }
} finally { $env:GITHUB_REPOSITORY = $previousRepository; Pop-Location }
