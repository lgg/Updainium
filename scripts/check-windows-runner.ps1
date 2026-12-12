param(
    [Parameter(Mandatory=$true)]
    [ValidateSet('x86_64-pc-windows-msvc','aarch64-pc-windows-msvc')]
    [string]$Target
)
$ErrorActionPreference = 'Stop'
# Inspect the existing tools only. Never invoke rustup installation, winget,
# Chocolatey, Visual Studio Installer or a Node toolchain installer.
foreach ($tool in @('node.exe','npm.cmd','cargo.exe','rustc.exe')) {
    if (!(Get-Command $tool -CommandType Application -ErrorAction SilentlyContinue)) {
        throw "Missing $tool on the runner PATH. Ask the owner to provision it."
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
    throw "Node.js 22.18+ (22.x) or 24.x is required for SvelteKit and native TypeScript tests; found $node. Ask the owner. No toolchain was installed."
}
Write-Output "Existing supported Node.js: $node"
$npm = & npm.cmd --version
if ($LASTEXITCODE -ne 0) { throw 'Existing npm is unavailable.' }
# rustup proxies can download a missing default toolchain on invocation.
if (Get-Command rustup.exe -CommandType Application -ErrorAction SilentlyContinue) {
    $installed = @(& rustup.exe toolchain list)
    if ($LASTEXITCODE -ne 0 -or !$installed.Count) { throw 'No existing Rust toolchain. Ask the owner.' }
    $active = (& rustup.exe show active-toolchain 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or !$active) { throw 'No usable active Rust toolchain. Ask the owner.' }
    $name = ($active -split '\s+')[0]
    if (!($installed | Where-Object { ($_ -split '\s+')[0] -eq $name })) { throw "Active Rust toolchain $name is not installed." }
    $targets = @(& rustup.exe target list --installed --toolchain $name)
    if ($LASTEXITCODE -ne 0 -or $targets -notcontains $Target) { throw "Missing existing Rust target $Target. Ask the owner." }
    $env:RUSTUP_TOOLCHAIN = $name
    if ($env:GITHUB_ENV) { [IO.File]::AppendAllText($env:GITHUB_ENV, "RUSTUP_TOOLCHAIN=$name`n", (New-Object System.Text.UTF8Encoding($false))) }
}
$rust = & rustc.exe --version
if ($LASTEXITCODE -ne 0) { throw 'Existing rustc is unavailable.' }
$cargo = & cargo.exe --version
if ($LASTEXITCODE -ne 0) { throw 'Existing Cargo is unavailable.' }
$lib = & rustc.exe --print target-libdir --target $Target
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $lib -PathType Container) -or !(Get-ChildItem -LiteralPath $lib -Filter 'libstd-*.rlib' -File | Select-Object -First 1)) {
    throw "Rust standard library for $Target is missing. Ask the owner."
}
Write-Output "Existing tools: $node; npm $npm; $rust; $cargo; target $Target"
