param(
    [Parameter(Mandatory=$true)]
    [ValidateSet('x86_64-pc-windows-msvc','aarch64-pc-windows-msvc')]
    [string]$Target,
    [switch]$ExactReleaseToolchain
)
$ErrorActionPreference = 'Stop'
# Inspect the existing tools only. Never invoke rustup installation, winget,
# Chocolatey, Visual Studio Installer or a Node toolchain installer.
foreach ($tool in @('node.exe','npm.cmd','cargo.exe','rustc.exe')) {
    if (!(Get-Command $tool -CommandType Application -ErrorAction SilentlyContinue)) {
        throw "Missing $tool on the runner PATH. Check the GitHub-hosted Windows image and workflow toolchain setup."
    }
}
$node = & node.exe --version
$nodeExit = $LASTEXITCODE
$nodeVersion = [regex]::Match(([string]$node).Trim(), '^v(\d+)\.(\d+)\.(\d+)$')
$nodeSupported = $false
if ($nodeVersion.Success) {
    $major = [int]$nodeVersion.Groups[1].Value
    $minor = [int]$nodeVersion.Groups[2].Value
    $nodeSupported = ($major -eq 22 -and $minor -ge 18) -or $major -eq 24
}
if ($nodeExit -ne 0 -or !$nodeSupported) {
    throw "Node.js 22.18+ (22.x) or 24.x is required for SvelteKit and native TypeScript tests; found $node. Check the Node setup step."
}
Write-Output "Existing supported Node.js: $node"
$npm = & npm.cmd --version
if ($LASTEXITCODE -ne 0) { throw 'Existing npm is unavailable.' }
# rustup proxies can download a missing default toolchain on invocation.
if (Get-Command rustup.exe -CommandType Application -ErrorAction SilentlyContinue) {
    $installed = @(& rustup.exe toolchain list)
    if ($LASTEXITCODE -ne 0 -or !$installed.Count) { throw 'No existing Rust toolchain. Check the workflow toolchain setup.' }
    $active = (& rustup.exe show active-toolchain 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or !$active) { throw 'No usable active Rust toolchain. Check the workflow toolchain setup.' }
    $name = ($active -split '\s+')[0]
    if (!($installed | Where-Object { ($_ -split '\s+')[0] -eq $name })) { throw "Active Rust toolchain $name is not installed." }
    $targets = @(& rustup.exe target list --installed --toolchain $name)
    if ($LASTEXITCODE -ne 0 -or $targets -notcontains $Target) { throw "Missing existing Rust target $Target. Check the workflow toolchain setup." }
    $env:RUSTUP_TOOLCHAIN = $name
    if ($env:GITHUB_ENV) { [IO.File]::AppendAllText($env:GITHUB_ENV, "RUSTUP_TOOLCHAIN=$name`n", (New-Object System.Text.UTF8Encoding($false))) }
}
$rust = & rustc.exe --version
if ($LASTEXITCODE -ne 0) { throw 'Existing rustc is unavailable.' }
$cargo = & cargo.exe --version
if ($LASTEXITCODE -ne 0) { throw 'Existing Cargo is unavailable.' }
$lib = & rustc.exe --print target-libdir --target $Target
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $lib -PathType Container) -or !(Get-ChildItem -LiteralPath $lib -Filter 'libstd-*.rlib' -File | Select-Object -First 1)) {
    throw "Rust standard library for $Target is missing. Check the workflow toolchain setup."
}
if ($ExactReleaseToolchain) {
    $verbose = (& rustc.exe -Vv | Out-String)
    if ($LASTEXITCODE -ne 0 -or ([string]$node).Trim() -cne 'v24.23.0' -or
        ([string]$npm).Trim() -cne '11.21.3' -or
        ([string]$rust) -notmatch '^rustc 1\.100\.1 ' -or
        $verbose -notmatch '(?m)^commit-hash: 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf\s*
        ([string]$cargo) -notmatch '^cargo 1\.100\.1 \(3acc79c0c ' ) {
        throw 'Resolved toolchain differs from the reviewed release profile.'
    }
}
Write-Output "Existing tools: $node; npm $npm; $rust; $cargo; target $Target"
 -or
        ([string]$cargo) -notmatch '^cargo 1\.100\.1 \(3acc79c0c ' ) {
        throw 'Resolved toolchain differs from the reviewed release profile.'
    }
}
Write-Output "Existing tools: $node; npm $npm; $rust; $cargo; target $Target"
