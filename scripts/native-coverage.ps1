param([Parameter(Mandatory=$true)][string]$Evidence)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$Evidence = (Resolve-Path -LiteralPath $Evidence).Path
$sysroot = (& rustc --print sysroot).Trim()
if ($LASTEXITCODE -ne 0 -or !$sysroot) { throw 'Rust sysroot unavailable.' }
$hostTriple = (& rustc -vV | Where-Object { $_ -match '^host: ' }) -replace '^host: ', ''
if ($LASTEXITCODE -ne 0 -or !$hostTriple) { throw 'Rust host identity unavailable.' }
$bin = Join-Path $sysroot "lib/rustlib/$hostTriple/bin"
$profdata = Join-Path $bin 'llvm-profdata.exe'
$cov = Join-Path $bin 'llvm-cov.exe'
foreach ($tool in @($profdata,$cov)) {
    if (!(Test-Path -LiteralPath $tool -PathType Leaf)) { throw "Missing pinned-toolchain LLVM coverage tool: $tool" }
}
$objects = @(
    Get-Content -LiteralPath (Join-Path $Evidence 'cargo-test.jsonl') | ForEach-Object {
        if ($_ -notmatch '^\{') { return }
        try { $message = $_ | ConvertFrom-Json -ErrorAction Stop } catch { return }
        if ($message.reason -eq 'compiler-artifact' -and $message.profile.test -eq $true -and $message.executable) {
            $message.executable
        }
    } | Sort-Object -Unique
)
if (!$objects.Count) { throw 'Cargo emitted no test executables for coverage.' }
foreach ($object in $objects) {
    if (!(Test-Path -LiteralPath $object -PathType Leaf)) { throw "Missing exact test executable: $object" }
}
$profiles = @(Get-ChildItem -LiteralPath $Evidence -Filter '*.profraw' -File | Select-Object -ExpandProperty FullName)
if (!$profiles.Count) { throw 'Native tests emitted no LLVM profiles.' }
$merged = Join-Path $Evidence 'native.profdata'
& $profdata merge -sparse -o $merged @profiles
if ($LASTEXITCODE -ne 0) { throw 'Native coverage profile merge failed.' }
$arguments = @("-instr-profile=$merged", '--ignore-filename-regex=[\\/](registry|rustc|target)[\\/]', $objects[0])
foreach ($object in ($objects | Select-Object -Skip 1)) { $arguments += "-object=$object" }
& $cov report @arguments | Tee-Object -FilePath (Join-Path $Evidence 'native-coverage.txt')
if ($LASTEXITCODE -ne 0) { throw 'Native coverage report failed.' }
& $cov export --format=lcov @arguments | Set-Content -LiteralPath (Join-Path $Evidence 'native-coverage.lcov') -Encoding utf8
if ($LASTEXITCODE -ne 0) { throw 'Native LCOV export failed.' }
if (!(Select-String -LiteralPath (Join-Path $Evidence 'native-coverage.lcov') -Pattern '^SF:' -Quiet)) { throw 'Native LCOV report contained no source files.' }
