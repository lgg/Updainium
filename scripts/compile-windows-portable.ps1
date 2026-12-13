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
$previousNotices = $env:UPDAINIUM_RELEASE_NOTICES
$noticeStage = Join-Path ([IO.Path]::GetTempPath()) ('updainium-notices-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($noticeStage) | Out-Null
try {
    $source = Join-Path $noticeStage 'fxtranslate'
    & git init --quiet $source
    if ($LASTEXITCODE -ne 0) { throw 'Could not initialize pinned source checkout.' }
    & git -C $source fetch --quiet --depth 1 https://github.com/gregtatum/translations.git f2f77cd302bf616367aaf836c034af23dff6266f
    if ($LASTEXITCODE -ne 0) { throw 'Could not obtain pinned fxtranslate source.' }
    & git -C $source checkout --quiet --detach FETCH_HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Could not check out pinned fxtranslate source.' }
    $env:UPDAINIUM_RELEASE_NOTICES = Join-Path $noticeStage 'notices.txt'
    & node.exe scripts/distribution-notices.mjs $env:UPDAINIUM_RELEASE_NOTICES $Target $Repository $source
    if ($LASTEXITCODE -ne 0) { throw 'Distribution license collection failed.' }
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
} finally { $env:GITHUB_REPOSITORY = $previousRepository; $env:UPDAINIUM_RELEASE_NOTICES = $previousNotices; Remove-Item -LiteralPath $noticeStage -Recurse -Force; Pop-Location }
