param([string]$ExtractorPath, [switch]$TransportOnly, [switch]$ReclaimOnly)
if ($TransportOnly -and $ReclaimOnly) { throw "Select only one targeted test mode." }
if (!$TransportOnly -and !$ReclaimOnly) {
    if (!$ExtractorPath) { throw "ExtractorPath is required for the transaction suite." }
    $env:UPDAINIUM_EXTRACTOR = (Resolve-Path -LiteralPath $ExtractorPath).Path
}
$ErrorActionPreference = 'Stop'
# Windows PowerShell must use its own built-in modules, not a parent pwsh module path.
$env:PSModulePath = [IO.Path]::Combine($PSHOME, 'Modules')
$root = Join-Path ([IO.Path]::GetTempPath()) ('updainium-portable-test-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($root) | Out-Null
$script = [IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\src-tauri\src\portable.ps1'))
$directory = Join-Path $root 'App'
$sourceId = 'portable-test'
$sourceUrl = 'https://github.com/example/portable-test'
function Assert([bool]$condition, [string]$message) { if (!$condition) { throw $message } }
function New-Zip([string]$name, [hashtable]$entries) {
    Add-Type -AssemblyName System.IO.Compression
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
# Match the production worker contract: stdout is JSON; stderr is diagnostics.
# Read both pipes concurrently so a diagnostic cannot block the child or corrupt JSON.
function Invoke-PortableWorker([string]$workerScript) {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
    $info.Arguments = '-NoLogo -NoProfile -NonInteractive -Command "[Console]::InputEncoding=[Text.UTF8Encoding]::new($false); & ([scriptblock]::Create([Console]::In.ReadToEnd()))"'
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    $info.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
    # .NET Framework creates the redirected stdin writer from Console.InputEncoding.
    # Its preamble must be empty before Start, even when writing via BaseStream.
    $oldInputEncoding = [Console]::InputEncoding
    try {
        [Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
        $process = [Diagnostics.Process]::Start($info)
    } finally { [Console]::InputEncoding = $oldInputEncoding }
    try {
        $stdoutTask = $process.StandardOutput.ReadToEndAsync()
        $stderrTask = $process.StandardError.ReadToEndAsync()
        # Write UTF-8 bytes directly (StreamWriter's default encoding may be different).
        $bytes = [Text.UTF8Encoding]::new($false).GetBytes($workerScript)
        $process.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
        $process.StandardInput.Close()
        if (!$process.WaitForExit(600000)) {
            $process.Kill()
            $process.WaitForExit()
            throw 'Portable integration worker timed out.'
        }
        return @{ code = $process.ExitCode; stdout = $stdoutTask.GetAwaiter().GetResult(); stderr = $stderrTask.GetAwaiter().GetResult() }
    } finally { $process.Dispose() }
}
function Run-Operation([string]$operation, [string]$archive = '', [string]$version = '', [string]$target = $directory, [bool]$shouldFail = $false, [string]$digestOverride = '', [string]$executable = 'App.exe', [string]$expectedError = '', [int]$retention = 1, [string]$snapshotId = '', [string]$destination = '', [bool]$startupVerified = $false, [string]$catalogPath = '', [string]$revision = '', [bool]$standaloneExe = $false, [string]$startupDataRevision = '') {
    $sha = if ($archive) {
        $algorithm = [Security.Cryptography.SHA256]::Create()
        try { [BitConverter]::ToString($algorithm.ComputeHash([IO.File]::ReadAllBytes($archive))).Replace('-', '') }
        finally { $algorithm.Dispose() }
    } else { '' }
    if ($digestOverride) { $sha = $digestOverride }
    $env:UPDAINIUM_PORTABLE_INPUT = @{ operation = $operation; directory = $target; sourceId = $sourceId; sourceUrl = $sourceUrl; archive = $archive; version = $version; sha256 = $sha; executable = $executable; retention = $retention; snapshotId = $snapshotId; destination = $destination; startupVerified = $startupVerified; startupDataRevision = $(if($startupDataRevision){$startupDataRevision}else{$null}); catalogPath = $catalogPath; revision = $revision; standaloneExe = $standaloneExe } | ConvertTo-Json -Compress
    $result = Invoke-PortableWorker $script
    if ($shouldFail) {
        Assert ($result.code -ne 0) "Expected $operation to fail for $target"
        if ($expectedError) { Assert ($result.stderr -match [regex]::Escape($expectedError)) "Unexpected failure for $operation at $target (expected '$expectedError'): $($result.stderr); stdout: $($result.stdout)" }
        return
    }
    Assert ($result.code -eq 0) "Operation $operation failed at $target (exit $($result.code)): $($result.stderr); stdout: $($result.stdout)"
    if ($result.stderr.Trim()) { Write-Host "Portable $operation diagnostic: $($result.stderr.Trim())" }
    try { return (ConvertFrom-Json -InputObject $result.stdout -ErrorAction Stop) }
    catch { throw "Invalid JSON for portable $operation at ${target}: $($_.Exception.Message); stdout: $($result.stdout); stderr: $($result.stderr)" }
}
# Verify the actual installation and relocation ACLs without rewriting them.
function Assert-ReclaimFixtureAcl([string[]]$folders) {
    $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User
    foreach($folder in $folders){
        Assert ($folder.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase)) 'ACL fixture escaped its private test root'
        foreach($entry in (@(Get-Item -LiteralPath $folder)+@(Get-ChildItem -LiteralPath $folder -Recurse -Force))){
            $acl=Get-Acl -LiteralPath $entry.FullName
            Assert ($acl.GetOwner([Security.Principal.SecurityIdentifier]).Value -ceq $sid.Value -and !$acl.AreAccessRulesProtected -and !(@($acl.Access|Where-Object {!$_.IsInherited}).Count)) "Unsupported fixture ACL at $($entry.FullName): $($acl.Sddl)"
        }
    }
}
# Preserve the original NTFS file by same-volume rename; modify an exact byte
# copy instead. Restoring by Set-Acl or icacls /reset may change inherited
# descriptor flags even when the effective permissions look identical.
function Save-AclFixtureFile([string]$path) {
    Assert ($path.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase)) 'ACL fixture escaped its private test root'
    $saved=Join-Path ([IO.Path]::GetDirectoryName($path)) ('.acl-original-'+[Guid]::NewGuid().ToString('N'))
    # The original must not be visible to the portable tree inventory.
    $saved=Join-Path $root ([IO.Path]::GetFileName($saved))
    $sddl=(Get-Acl -LiteralPath $path).Sddl
    $hash=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
    [IO.File]::Move($path,$saved)
    try {
        Assert ((Get-Acl -LiteralPath $saved).Sddl -ceq $sddl) 'Same-volume rename changed original ACL'
        [IO.File]::Copy($saved,$path)
        $owner=(Get-Acl -LiteralPath $saved).GetOwner([Security.Principal.SecurityIdentifier])
        $ownerOutput=& (Join-Path $env:SystemRoot 'System32\icacls.exe') $path /setowner ('*'+$owner.Value) /Q
        Assert ($LASTEXITCODE -eq 0) "Fixture copy owner update failed: $ownerOutput"
        Assert ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ceq $hash) 'ACL test copy changed package bytes'
    } catch {
        if([IO.File]::Exists($path)){[IO.File]::Delete($path)}
        [IO.File]::Move($saved,$path)
        throw
    }
    return @{path=$path;saved=$saved;sddl=$sddl;hash=$hash}
}
function Restore-AclFixtureFile($fixture) {
    [IO.File]::Delete($fixture.path)
    [IO.File]::Move($fixture.saved,$fixture.path)
    Assert ((Get-Acl -LiteralPath $fixture.path).Sddl -ceq $fixture.sddl) 'Fixture did not restore original ACL exactly'
    Assert ((Get-FileHash -LiteralPath $fixture.path -Algorithm SHA256).Hash -ceq $fixture.hash) 'Fixture did not restore original bytes exactly'
}
function Install-ReclaimFixture([string]$archive,[string]$version,[string]$target) {
    Run-Operation -operation install -archive $archive -version $version -target $target -standaloneExe ([bool]$ReclaimOnly)
}
try {
    # Regression: successful stderr is not JSON, and a failed worker preserves its diagnostic.
    $probe = Invoke-PortableWorker '[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); [Console]::Error.WriteLine("diagnostic"); [Console]::WriteLine(''{"version":"probe"}''); exit 0'
    Assert ($probe.code -eq 0 -and $probe.stderr.Trim() -eq 'diagnostic' -and (ConvertFrom-Json -InputObject $probe.stdout).version -eq 'probe') "Worker stream separation failed: $(ConvertTo-Json -InputObject $probe -Compress)"
    $probe = Invoke-PortableWorker '[Console]::Error.WriteLine("expected failure"); exit 7'
    Assert ($probe.code -eq 7 -and $probe.stderr.Trim() -eq 'expected failure' -and !$probe.stdout.Trim()) "Worker exit status or diagnostic lost: $(ConvertTo-Json -InputObject $probe -Compress)"
    if ($TransportOnly) { Write-Output 'Portable worker transport checks passed.'; return }
    $v1 = New-Zip 'v1.zip' @{ 'App/App.exe' = 'version 1'; 'App/obsolete.txt' = 'old'; 'App/config.ini' = 'default' }
    $v2 = New-Zip 'v2.zip' @{ 'App.exe' = 'version 2'; 'config.ini' = 'default' }
    if ($ReclaimOnly) {
        # Generate a clean, inert PE without inherited system-file extended attributes.
        $v1=Join-Path $root 'reclaim-v1.exe'
        $v2=Join-Path $root 'reclaim-v2.exe'
        Add-Type -TypeDefinition 'public static class ReclaimFixture { public static void Main() {} }' -Language CSharp -OutputAssembly $v1 -OutputType ConsoleApplication
        [IO.File]::Copy($v1,$v2)
        $stream=[IO.File]::Open($v2,[IO.FileMode]::Append)
        try {$stream.WriteByte(42)} finally {$stream.Dispose()}
    } else {
    # Disposable bytes from the build's own executable; never launch the fixture.
    $singleDir=Join-Path $root 'Standalone'
    $single1=Join-Path $root 'portable-v1.exe'
    $single2=Join-Path $root 'portable-v2.exe'
    [IO.File]::Copy($env:UPDAINIUM_EXTRACTOR,$single1)
    [IO.File]::Copy($single1,$single2)
    $stream=[IO.File]::Open($single2,[IO.FileMode]::Append)
    try {$stream.WriteByte(42)} finally {$stream.Dispose()}
    $state=Run-Operation -operation install -archive $single1 -version '4.0.0.8' -target $singleDir -executable 'ContextMenuManager.exe' -standaloneExe $true
    Assert ($state.version -eq '4.0.0.8') 'Standalone install failed'
    $expectedOwner=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    foreach($ownedPath in @($singleDir,(Join-Path $singleDir 'ContextMenuManager.exe'),(Join-Path $singleDir '.updainium-portable.json'))){
        $ownedAcl=Get-Acl -LiteralPath $ownedPath
        Assert ($ownedAcl.GetOwner([Security.Principal.SecurityIdentifier]).Value -ceq $expectedOwner) "Fresh transaction object has unexpected owner: $ownedPath"
    }
    Set-Content -LiteralPath (Join-Path $singleDir 'user.txt') -Value 'preserve'
    Run-Operation -operation install -archive $single2 -version '4.0.0.9' -target $singleDir -executable 'ContextMenuManager.exe' -standaloneExe $true -shouldFail $true -digestOverride ('0'*64) -expectedError 'checksum mismatch'
    Assert ((Run-Operation status '' '' $singleDir).version -eq '4.0.0.8') 'Checksum failure changed active version'
    $state=Run-Operation -operation install -archive $single2 -version '4.0.0.9' -target $singleDir -executable 'ContextMenuManager.exe' -standaloneExe $true
    Assert ($state.version -eq '4.0.0.9' -and $state.rollback) 'Standalone update failed'
    $singleManifest=Get-Content -LiteralPath (Join-Path $singleDir '.updainium-portable.json') -Raw | ConvertFrom-Json
    Assert ($singleManifest.packageFormat -eq 'exe' -and @($singleManifest.files).Count -eq 1) 'Standalone package ownership is not exact'
    Assert ((Run-Operation rollback '' '' $singleDir).version -eq '4.0.0.8') 'Standalone rollback failed'
    Assert (Test-Path -LiteralPath (Join-Path $singleDir 'user.txt')) 'Standalone update lost user data'
    Run-Operation -operation install -archive $v2 -version '4.0.0.10' -target $singleDir -shouldFail $true -expectedError 'Cannot switch the format'
    Run-Operation uninstall '' '' $singleDir | Out-Null
    Assert (Test-Path -LiteralPath (Join-Path $singleDir 'user.txt')) 'Standalone uninstall removed user data'
    $state = Run-Operation install $v1 'v1'
    $sourceUrl = 'https://github.com/Example/Portable-Test'
    Assert ((Run-Operation status).version -eq 'v1') 'GitHub repository case change broke ownership'
    $sourceUrl = 'https://github.com/example/portable-test'
    Assert ($state.version -eq 'v1') 'Initial version was not saved'
    Assert ((Run-Operation open-folder).version -eq 'v1') 'Owned folder was not recognized'
    Run-Operation open-folder '' '' (Join-Path $root 'Missing') $true
    Run-Operation open-folder '' '' (Join-Path $directory '..') $true
    $launchState = Run-Operation launch
    Assert (!$launchState.running -and @($launchState.processIds).Count -eq 0) 'Stopped app must not report a running process'
    Assert ((Get-Content (Join-Path $directory 'App.exe') -Raw) -eq 'version 1') 'Wrapper folder was not flattened'
    $verified = Run-Operation launch '' '' $directory $false '' 'App.exe' '' 1 '' '' $true
    Assert ($verified.version -eq 'v1') 'Unchanged startup package was rejected'
    $exePath = Join-Path $directory 'App.exe'
    $originalBytes = [IO.File]::ReadAllBytes($exePath)
    try {
        [IO.File]::WriteAllText($exePath, 'modified executable')
        Run-Operation launch '' '' $directory $true '' 'App.exe' 'Managed package file changed' 1 '' '' $true
    } finally { [IO.File]::WriteAllBytes($exePath, $originalBytes) }
    $extra=Join-Path $directory 'unowned.dll'
    try {
        [IO.File]::WriteAllText($extra, 'additional executable content')
        Run-Operation launch '' '' $directory $true '' 'App.exe' 'Unknown non-data file' 1 '' '' $true
    } finally { Remove-Item -LiteralPath $extra -Force }
    $settingsFile=Join-Path $directory 'local-settings.json'
    try {
        [IO.File]::WriteAllText($settingsFile,'{"theme":"dark"}')
        Run-Operation launch '' '' $directory $true '' 'App.exe' 'Login launch requires' 1 '' '' $true
        $dataReview=Run-Operation startup-review
        Assert ($dataReview.revision -cmatch '^[a-f0-9]{64}$' -and @($dataReview.files).Count -eq 1) 'Extra text review is missing'
        Assert ($dataReview.files[0].path -eq 'local-settings.json' -and $dataReview.files[0].text -eq '{"theme":"dark"}') 'Extra text preview differs'
        $reviewed=Run-Operation -operation launch -startupVerified $true -startupDataRevision $dataReview.revision
        Assert ($reviewed.version -eq 'v1') 'Exact reviewed data was refused'
        [IO.File]::WriteAllText($settingsFile,'{"theme":"light"}')
        Run-Operation -operation launch -startupVerified $true -startupDataRevision $dataReview.revision -shouldFail $true -expectedError 'Login launch requires'
        [IO.File]::WriteAllBytes($settingsFile,[byte[]]@(0,1,2,3))
        Run-Operation -operation startup-review -shouldFail $true -expectedError 'Non-text'
    } finally { Remove-Item -LiteralPath $settingsFile -Force }
    Set-Content -LiteralPath (Join-Path $directory 'user.txt') -Value 'user data'
    # The package bytes are unchanged but its ACL is locally customized.
    $packageAcl=Get-Acl -LiteralPath $exePath
    $packageFixture=Save-AclFixtureFile $exePath
    $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User
    $icacls=Join-Path $env:SystemRoot 'System32\icacls.exe'
    $output=& $icacls $exePath /grant ('*'+$sid.Value+':(R)') /Q
    Assert ($LASTEXITCODE -eq 0) "Package ACL fixture failed: $output"
    $customAcl=(Get-Acl -LiteralPath $exePath).Sddl
    Assert ($customAcl -cne $packageAcl.Sddl) 'Package ACL fixture did not change metadata'
    try {
        Run-Operation install $v2 'v2' $directory $true '' 'App.exe' 'access metadata differs'
        Assert ((Get-Acl -LiteralPath $exePath).Sddl -ceq $customAcl) 'Rejected update changed package ACL'
        Assert ((Get-Content -LiteralPath $exePath -Raw) -eq 'version 1') 'Rejected ACL update changed package bytes'
    } finally {
        Restore-AclFixtureFile $packageFixture
    }
    $state = Run-Operation install $v2 'v2'
    Assert ($state.version -eq 'v2' -and $state.rollback) 'Update or backup failed'
    Assert (!(Test-Path (Join-Path $directory 'obsolete.txt'))) 'Obsolete package file was not removed'
    Assert (Test-Path (Join-Path $directory 'user.txt')) 'User data disappeared'
    $manifest = Get-Content -LiteralPath (Join-Path $directory '.updainium-portable.json') -Raw | ConvertFrom-Json
    $txn = Join-Path $root ('.updainium-txn-' + $manifest.directoryKey)
    $backup = Join-Path $root ('.updainium-previous-' + $manifest.directoryKey)
    function New-Transaction {
        [IO.Directory]::CreateDirectory($txn) | Out-Null
        @{ schema = 1; sourceId = $sourceId; sourceUrl = $sourceUrl; directoryKey = $manifest.directoryKey } |
            ConvertTo-Json -Compress | Set-Content -LiteralPath (Join-Path $txn 'transaction.json') -Encoding UTF8
    }
    # Simulate interruption after promotion, before the final recovery call.
    # Alter only an ACL and require the original package to remain protected.
    $aclDir=Join-Path $root 'AclRecovery'
    $null=Run-Operation install $v1 'v1' $aclDir
    $aclManifest=Get-Content -LiteralPath (Join-Path $aclDir '.updainium-portable.json') -Raw | ConvertFrom-Json
    $aclTxn=Join-Path $root ('.updainium-txn-'+$aclManifest.directoryKey)
    $originalScript=$script
    $boundary='        } finally {'+[Environment]::NewLine+'            Recover-Transaction $txn $root $backup'
    if(!$script.Contains($boundary)){$boundary='        } finally {'+"`n"+'            Recover-Transaction $txn $root $backup'}
    Assert ($script.Contains($boundary)) 'Promotion recovery fixture boundary missing'
    try {
        $script=$script.Replace($boundary,('        } finally {'+"`n"+'            Fail "fixture interrupted after promotion"'))
        Run-Operation install $v2 'v2' $aclDir $true '' 'App.exe' 'fixture interrupted after promotion'
    } finally {$script=$originalScript}
    $ready=Get-Content -LiteralPath (Join-Path $aclTxn 'ready') -Raw | ConvertFrom-Json
    Assert ($ready.schema -eq 3 -and $ready.originalDigest -match '^[a-fA-F0-9]{64}$') 'Missing metadata-bound ready evidence'
    $promotedExe=Join-Path $aclDir 'App.exe'
    $promotedAcl=Get-Acl -LiteralPath $promotedExe
    $promotedFixture=Save-AclFixtureFile $promotedExe
    $output=& $icacls $promotedExe /grant ('*'+$sid.Value+':(R)') /Q
    Assert ($LASTEXITCODE -eq 0) "Promoted ACL fixture failed: $output"
    Assert ((Get-Acl -LiteralPath $promotedExe).Sddl -cne $promotedAcl.Sddl) 'Promoted ACL fixture did not change metadata'
    try {
        Run-Operation status '' '' $aclDir $true '' 'App.exe' 'Promoted tree differs'
        Assert (Test-Path -LiteralPath (Join-Path $aclTxn 'current\App.exe')) 'ACL mismatch consumed original package'
        Assert (Test-Path -LiteralPath (Join-Path $aclTxn 'ready')) 'ACL mismatch consumed ready evidence'
    } finally {
        Restore-AclFixtureFile $promotedFixture
    }
    Assert ((Run-Operation status '' '' $aclDir).version -eq 'v2') 'Restored ACL could not recover promotion'
    # Oversized/unrecognized metadata must never trigger recovery or mutate live data.
    [IO.Directory]::CreateDirectory($txn) | Out-Null
    [IO.File]::WriteAllText((Join-Path $txn 'transaction.json'),('x'*65537))
    Run-Operation status '' '' $directory $true '' 'App.exe' 'oversized portable metadata'
    Assert (Test-Path -LiteralPath $txn) 'Oversized transaction evidence was deleted'
    Assert ((Get-Content -LiteralPath (Join-Path $directory 'App.exe') -Raw) -eq 'version 2') 'Invalid recovery journal changed installed files'
    Remove-Item -LiteralPath $txn -Recurse -Force
    New-Transaction
    Run-Operation open-folder '' '' $directory $true '' 'App.exe' 'requires recovery'
    Assert (Test-Path -LiteralPath $txn) 'Folder browsing triggered transaction recovery'
    [IO.Directory]::CreateDirectory((Join-Path $txn 'stage')) | Out-Null
    [IO.Directory]::Move($directory, (Join-Path $txn 'current'))
    Assert ((Run-Operation status).version -eq 'v2') 'Interrupted swap did not restore original directory'
    Assert (!(Test-Path $txn)) 'Interrupted transaction was not cleaned'
    Assert (Test-Path $backup) 'Interrupted swap lost previous version'
    $state = Run-Operation rollback
    Assert ($state.version -eq 'v1') 'Rollback failed'
    Assert (Test-Path (Join-Path $directory 'obsolete.txt')) 'Previous files were not restored'
    New-Transaction
    # A legacy recovery fixture must use a real managed tree, not Copy-Item:
    # copying under an elevated token can assign Administrators ownership.
    # Rename the existing backup into the simulated stage, preserving NTFS ACLs.
    $legacyStage=Join-Path $txn 'stage'
    $legacyAcl=@{}
    foreach($entry in (@(Get-Item -LiteralPath $backup)+@(Get-ChildItem -LiteralPath $backup -Recurse -Force))){
        $legacyAcl[$entry.FullName.Substring($backup.Length)]=(Get-Acl -LiteralPath $entry.FullName).Sddl
    }
    [IO.Directory]::Move($backup,$legacyStage)
    [IO.Directory]::Move($directory, (Join-Path $txn 'current'))
    [IO.Directory]::Move($legacyStage, $directory)
    foreach($relative in $legacyAcl.Keys){
        Assert ((Get-Acl -LiteralPath ($directory+$relative)).Sddl -ceq $legacyAcl[$relative]) "Legacy promotion changed original ACL: $relative"
    }
    Assert ((Run-Operation status).version -eq 'v2') 'Promoted transaction was not recovered'
    Assert (!(Test-Path $txn)) 'Promoted transaction was not cleaned'
    Assert ((Run-Operation rollback).version -eq 'v1') 'Recovered backup could not be restored'
    Remove-Item -LiteralPath (Join-Path $directory 'App.exe')
    $state = Run-Operation status
    Assert ($state.version -eq 'v1' -and !$state.executable) 'Missing executable did not preserve installed version'
    $state = Run-Operation install $v1 'v1'
    Assert ([bool]$state.executable) 'Repair failed'
    Assert ($state.rollback) 'Repair discarded the last intact backup'
    $sourceId = 'readded-source'
    Assert ((Run-Operation status).version -eq 'v1') 'Re-added repository could not reattach to managed folder'
    $sourceUrl = 'https://github.com/example/different-app'
    Run-Operation status '' '' $directory $true
    Run-Operation open-folder '' '' $directory $true
    $sourceUrl = 'https://github.com/example/portable-test'
    Run-Operation install $v2 'v2' $directory $true ('0' * 64)
    Assert ((Run-Operation status).version -eq 'v1') 'Invalid checksum changed installation'
    Set-Content -LiteralPath (Join-Path $directory 'config.ini') -Value 'my settings'
    Run-Operation install $v2 'v2' $directory $true
    Assert ((Run-Operation status).version -eq 'v1') 'Failed update changed the installed version'
    Assert ((Get-Content (Join-Path $directory 'config.ini') -Raw).Trim() -eq 'my settings') 'Failed update overwrote user settings'
    $bad = New-Zip 'bad.zip' @{ '../escape.txt' = 'bad'; 'App.exe' = 'bad' }
    Run-Operation install $bad 'bad' $directory $true
    Assert (!(Test-Path (Join-Path $root 'escape.txt'))) 'ZIP traversal escaped the staging folder'
    Assert ((Run-Operation status).version -eq 'v1') 'Rejected ZIP changed the active version'
    Assert ((Get-Content -LiteralPath (Join-Path $directory 'config.ini') -Raw).Trim() -eq 'my settings') 'Rejected ZIP changed user data'
    Assert (!(Test-Path -LiteralPath $txn)) 'Rejected ZIP left an unexpected transaction'
    Assert (Test-Path -LiteralPath $backup) 'Rejected ZIP removed rollback evidence'
    $reserved = New-Zip 'reserved.zip' @{ 'CON.txt' = 'bad'; 'App.exe' = 'bad' }
    Run-Operation install $reserved 'bad' $directory $true
    $foreign = Join-Path $root 'Foreign'
    [IO.Directory]::CreateDirectory($foreign) | Out-Null
    Set-Content -LiteralPath (Join-Path $foreign 'keep.txt') -Value 'keep'
    Run-Operation open-folder '' '' $foreign $true
    Run-Operation install $v2 'v2' $foreign $true
    Assert (Test-Path (Join-Path $foreign 'keep.txt')) 'Foreign folder was modified'
    # Uninstall may only remove unchanged, privately owned package files.
    $uninstallManifest=Get-Content -LiteralPath (Join-Path $directory '.updainium-portable.json') -Raw | ConvertFrom-Json
    $ownerSid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    foreach($managed in $uninstallManifest.files){
        $managedPath=Join-Path $directory $managed.path
        if((Test-Path -LiteralPath $managedPath -PathType Leaf) -and (Get-FileHash -LiteralPath $managedPath -Algorithm SHA256).Hash -ieq $managed.sha256){
            $acl=Get-Acl -LiteralPath $managedPath
            Assert ($acl.GetOwner([Security.Principal.SecurityIdentifier]).Value -ceq $ownerSid -and !$acl.AreAccessRulesProtected -and !(@($acl.Access|Where-Object {!$_.IsInherited}).Count)) "Unexpected ACL on unchanged package file $managedPath : $($acl.Sddl)"
        }
    }
    $state = Run-Operation uninstall
    Assert (!$state.version) 'Uninstalled version still detected'
    Run-Operation open-folder '' '' $directory $true
    Assert (Test-Path (Join-Path $directory 'user.txt')) 'Uninstall deleted user data'
    Assert (Test-Path (Join-Path $directory 'config.ini')) 'Uninstall deleted modified package data'
    $sourceUrl = 'https://github.com/webtorrent/webtorrent-desktop'
    $sourceId = 'webtorrent-test'
    $webtorrent = New-Zip 'webtorrent.zip' @{ 'WebTorrent-win32-x64/WebTorrent.exe' = 'main'; 'WebTorrent-win32-x64/elevate.exe' = 'helper'; 'WebTorrent-win32-x64/resources/crashpad_handler.exe' = 'helper' }
    $webDirectory = Join-Path $root 'WebTorrent'
    $webState = Run-Operation install $webtorrent 'v0.24.0' $webDirectory $false '' ''
    Assert ($webState.executable -eq (Join-Path $webDirectory 'WebTorrent.exe')) 'Repository name did not identify primary EXE'
    $ambiguous = New-Zip 'ambiguous.zip' @{ 'WebTorrent.exe' = 'main'; 'resources/WebTorrent.exe' = 'other' }
    Run-Operation install $ambiguous 'v0.25.0' (Join-Path $root 'Ambiguous') $true '' '' 'No unique EXE found'
    $helpers = New-Zip 'helpers.zip' @{ 'crashpad_handler.exe' = 'helper' }
    Run-Operation install $helpers 'v0.25.0' (Join-Path $root 'Helpers') $true '' '' 'No unique EXE found'
    Assert ((Run-Operation status '' '' $webDirectory).version -eq 'v0.24.0') 'Rejected archives changed the installed app'
    # Use a real child process to verify the exact executable PID, not just its filename.
    $sourceUrl = 'https://github.com/example/launch-test'
    $sourceId = 'launch-test'
    $fixtureExe = Join-Path $root 'LaunchTest.exe'
    Add-Type -TypeDefinition 'public static class LaunchFixture { public static void Main() { System.Threading.Thread.Sleep(120000); } }' -Language CSharp -OutputAssembly $fixtureExe -OutputType ConsoleApplication
    $launchZip = Join-Path $root 'launch-test.zip'
    $zip = [IO.Compression.ZipFile]::Open($launchZip,[IO.Compression.ZipArchiveMode]::Create)
    try { $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$fixtureExe,'LaunchTest.exe') } finally { $zip.Dispose() }
    $launchDirectory = Join-Path $root 'LaunchTest'
    $launchState = Run-Operation install $launchZip 'v1' $launchDirectory $false '' 'LaunchTest.exe'
    $child = Start-Process -FilePath $launchState.executable -PassThru
    try {
        $state = Run-Operation launch '' '' $launchDirectory
        Assert ($state.running -and @($state.processIds) -contains $child.Id) 'Running executable PID not identified'
        Run-Operation uninstall '' '' $launchDirectory $true '' 'LaunchTest.exe' 'Close the portable application'
    } finally {
        if (!$child.HasExited) { $child.Kill(); $child.WaitForExit() }
        $child.Dispose()
    }
    $state = Run-Operation launch '' '' $launchDirectory
    Assert (!$state.running -and @($state.processIds).Count -eq 0) 'Exited executable still detected'
    $sourceUrl = 'https://github.com/example/snapshot-test'
    $sourceId = 'snapshot-test'
    $snapDir = Join-Path $root 'Snapshots'
    $v3 = New-Zip 'v3.zip' @{ 'App.exe' = 'version 3'; 'config.ini' = 'default' }
    $v4 = New-Zip 'v4.zip' @{ 'App.exe' = 'version 4'; 'config.ini' = 'default' }
    $null = Run-Operation install $v1 'v1' $snapDir $false '' 'App.exe' '' 3
    $null = Run-Operation install $v2 'v2' $snapDir $false '' 'App.exe' '' 3
    $null = Run-Operation install $v3 'v3' $snapDir $false '' 'App.exe' '' 3
    $state = Run-Operation install $v4 'v4' $snapDir $false '' 'App.exe' '' 3
    Assert (@($state.snapshots).Count -eq 3) 'Three retained versions were not listed'
    $selected = @($state.snapshots | Where-Object { $_.version -eq 'v1' })[0]
    Assert ($selected.id -and $selected.id -ne 'previous') 'Old snapshot has no stable identifier'
    $snapManifest = Get-Content -LiteralPath (Join-Path $snapDir '.updainium-portable.json') -Raw | ConvertFrom-Json
    $snapTxn = Join-Path $root ('.updainium-txn-' + $snapManifest.directoryKey)
    [IO.Directory]::CreateDirectory($snapTxn) | Out-Null
    @{ schema = 1; sourceId = $sourceId; sourceUrl = $sourceUrl; directoryKey = $snapManifest.directoryKey; retention = 1; snapshotId = ([DateTime]::UtcNow.Ticks.ToString('D19') + '-' + [Guid]::NewGuid().ToString('N')); selectedSnapshot = $selected.id } |
        ConvertTo-Json -Compress | Set-Content -LiteralPath (Join-Path $snapTxn 'transaction.json') -Encoding UTF8
    $state = Run-Operation status '' '' $snapDir
    Assert ($state.version -eq 'v4' -and @($state.snapshots).Count -eq 3) 'Unprepared transaction consumed retained snapshots'
    Set-Content -LiteralPath (Join-Path $snapDir 'user.txt') -Value 'preserve'
    $state = Run-Operation rollback '' '' $snapDir $false '' 'App.exe' '' 1 $selected.id
    Assert ($state.version -eq 'v1') 'Selected older snapshot was not restored'
    Assert (@($state.snapshots).Count -eq 1) 'Retention reduction was not applied'
    Assert ((Get-Content -LiteralPath (Join-Path $snapDir 'user.txt')) -eq 'preserve') 'Rollback lost live user data'
    # Retention is a target, never permission to discard unique user data.
    $state = Run-Operation install $v2 'v2' $snapDir $false '' 'App.exe' '' 1
    $snapManifest = Get-Content -LiteralPath (Join-Path $snapDir '.updainium-portable.json') -Raw | ConvertFrom-Json
    $previousPath = Join-Path $root ('.updainium-previous-' + $snapManifest.directoryKey)
    Set-Content -LiteralPath (Join-Path $previousPath 'unique-user-data.txt') -Value 'only in previous version'
    $state = Run-Operation install $v3 'v3' $snapDir $false '' 'App.exe' '' 1
    $preserved = @(Get-ChildItem -LiteralPath $root -Directory -Force | Where-Object { $_.Name.StartsWith('.updainium-preserved-' + $snapManifest.directoryKey + '-') })
    Assert ($preserved.Count -ge 1 -and $state.cleanupPending -ge 1) 'Retention discarded unique previous-version user data'
    Assert (@($preserved | Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'unique-user-data.txt') }).Count -eq 1) 'Unique user data was not retained'
    # Alternate streams are not represented by the package hash and must be retained.
    $metadataDir=Join-Path $root 'MetadataRetention'
    $null=Run-Operation install $v1 'v1' $metadataDir
    $null=Run-Operation install $v2 'v2' $metadataDir
    $metadataManifest=Get-Content -LiteralPath (Join-Path $metadataDir '.updainium-portable.json') -Raw|ConvertFrom-Json
    $metadataPrevious=Join-Path $root ('.updainium-previous-'+$metadataManifest.directoryKey)
    Set-Content -LiteralPath (Join-Path $metadataPrevious 'App.exe') -Stream 'user-metadata' -Value 'preserve stream'
    $null=Run-Operation install $v3 'v3' $metadataDir
    $metadataHeld=@(Get-ChildItem -LiteralPath $root -Directory -Force|Where-Object {$_.Name.StartsWith('.updainium-preserved-'+$metadataManifest.directoryKey+'-')})
    Assert (@($metadataHeld|Where-Object {Get-Item -LiteralPath (Join-Path $_.FullName 'App.exe') -Stream 'user-metadata' -ErrorAction SilentlyContinue}).Count -eq 1) 'Retirement deleted an alternate data stream'
    # The same unsupported metadata must block a relocation before catalog switching.
    $metadataDest=Join-Path $root 'MetadataMove'
    Run-Operation relocate '' '' $metadataDir $true '' 'App.exe' 'Alternate data streams' 1 '' $metadataDest
    Assert (!(Test-Path -LiteralPath $metadataDest)) 'Unsupported metadata was published'
    Assert (Test-Path -LiteralPath (Join-Path $metadataDir 'App.exe')) 'Rejected relocation deleted source'
    # An update must not drop metadata from the active tree, even on an unchanged owned file.
    Set-Content -LiteralPath (Join-Path $metadataDir 'App.exe') -Stream 'active-metadata' -Value 'active stream'
    Run-Operation install $v2 'v2' $metadataDir $true '' 'App.exe' 'Alternate data streams'
    Assert ((Run-Operation status '' '' $metadataDir).version -eq 'v3') 'Unsupported active metadata changed installation'
    Assert ((Get-Content -LiteralPath (Join-Path $metadataDir 'App.exe') -Stream 'active-metadata') -eq 'active stream') 'Active stream was lost'
    # Relocation retains all originals, copies unique data and supports verified retry.
    $moveDest = Join-Path $root 'Relocated'
    $moveState = Run-Operation relocate '' '' $snapDir $false '' 'App.exe' '' 1 '' $moveDest
    Assert ($moveState.version -eq 'v3' -and (Test-Path -LiteralPath (Join-Path $moveDest 'App.exe'))) 'Relocation did not create verified live tree'
    Assert ((Get-Content -LiteralPath (Join-Path $moveDest 'user.txt')) -eq 'preserve') 'Relocation lost user data'
    Assert (Test-Path -LiteralPath (Join-Path $snapDir 'App.exe')) 'Relocation deleted source'
    $newState = Run-Operation status '' '' $moveDest
    Assert ($newState.version -eq 'v3' -and $newState.rollback -and $newState.cleanupPending -ge 1) 'Relocated rollback or protected copies not recognized'
    $moveState = Run-Operation relocate '' '' $snapDir $false '' 'App.exe' '' 1 '' $moveDest
    Assert ($moveState.version -eq 'v3') 'Verified relocation retry failed'
    Set-Content -LiteralPath (Join-Path $snapDir 'user.txt') -Value 'changed after copy'
    Run-Operation relocate '' '' $snapDir $true '' 'App.exe' 'Relocation plan changed' 1 '' $moveDest
    Assert ((Get-Content -LiteralPath (Join-Path $moveDest 'user.txt')) -eq 'preserve') 'Changed-source retry overwrote destination'
    $collision = Join-Path $root 'Collision'
    [IO.Directory]::CreateDirectory($collision) | Out-Null
    Set-Content -LiteralPath (Join-Path $collision 'unrelated.txt') -Value 'do not touch'
    Run-Operation relocate '' '' $snapDir $true '' 'App.exe' 'Destination or recovery path already exists' 1 '' $collision
    Assert ((Get-Content -LiteralPath (Join-Path $collision 'unrelated.txt')) -eq 'do not touch') 'Relocation overwrote unrelated destination'
    }
    # Reclamation is an explicit, journal-bound action. Unique data is never removed.
    $sourceUrl='https://github.com/example/reclaim-test';$sourceId='reclaim-test'
    $oldClean=Join-Path $root 'CleanOld';$newClean=Join-Path $root 'CleanNew'
    $null=Install-ReclaimFixture $v2 'v2' $oldClean
    $null=Run-Operation relocate '' '' $oldClean $false '' 'App.exe' '' 1 '' $newClean
    $catalogPath=Join-Path $root 'settings.json'
    @{version=1;sources=@(@{id=$sourceId;url=$sourceUrl;portableDirectory=$newClean})}|ConvertTo-Json -Depth 5|Set-Content -LiteralPath $catalogPath -Encoding UTF8
    Assert-ReclaimFixtureAcl @($oldClean,$newClean)
    # Destination process checks use the destination key, but must never accept
    # a manifest bound to another installation (including the original path).
    $destMarker=Join-Path $newClean '.updainium-portable.json'
    $destBytes=[IO.File]::ReadAllBytes($destMarker)
    $sourceMarker=Join-Path $oldClean '.updainium-portable.json'
    try {
        $wrongManifest=[Text.UTF8Encoding]::new($false,$true).GetString($destBytes)|ConvertFrom-Json
        $wrongManifest.directoryKey=(Get-Content -LiteralPath $sourceMarker -Raw|ConvertFrom-Json).directoryKey
        [IO.File]::WriteAllText($destMarker,($wrongManifest|ConvertTo-Json -Depth 6 -Compress),[Text.UTF8Encoding]::new($false))
        Run-Operation reclaim-preview '' '' $oldClean $true '' 'App.exe' 'The folder belongs to a different portable application or installation path' 1 '' $newClean $false $catalogPath
        Assert (Test-Path -LiteralPath (Join-Path $oldClean 'App.exe')) 'Wrong destination identity authorized cleanup'
    } finally { [IO.File]::WriteAllBytes($destMarker,$destBytes) }
    # An explicit ACE must block deletion even when all bytes are identical.
    $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User
    $icacls=Join-Path $env:SystemRoot 'System32\icacls.exe'
    $reclaimFixture=Save-AclFixtureFile (Join-Path $oldClean 'App.exe')
    try {
        $output=& $icacls (Join-Path $oldClean 'App.exe') /grant ('*'+$sid.Value+':(R)') /Q
        Assert ($LASTEXITCODE -eq 0) "Explicit ACL fixture failed: $output"
        Run-Operation reclaim-preview '' '' $oldClean $true '' 'App.exe' 'Explicit, shared or protected ownership metadata' 1 '' $newClean $false $catalogPath
        Assert (Test-Path -LiteralPath (Join-Path $oldClean 'App.exe')) 'Explicit ACL protection lost source'
    } finally { Restore-AclFixtureFile $reclaimFixture }
    Assert-ReclaimFixtureAcl @($oldClean,$newClean)
    $review=Run-Operation reclaim-preview '' '' $oldClean $false '' 'App.exe' '' 1 '' $newClean $false $catalogPath
    Assert ($review.files -ge 2 -and $review.bytes -gt 0) 'Exact original recovery review failed'
    Run-Operation reclaim-commit '' '' $oldClean $true '' 'App.exe' 'Recovery review changed' 1 '' $newClean $false $catalogPath ('A'*64)
    Assert (Test-Path -LiteralPath $oldClean) 'Stale review deleted original'
    $null=Run-Operation reclaim-commit '' '' $oldClean $false '' 'App.exe' '' 1 '' $newClean $false $catalogPath $review.revision
    Assert (!(Test-Path -LiteralPath $oldClean)) 'Verified original was not reclaimed'
    Assert ((Run-Operation status '' '' $newClean).version -eq 'v2') 'Reclamation modified current installation'
    Run-Operation reclaim-preview '' '' $oldClean $true '' 'App.exe' 'already reclaimed' 1 '' $newClean $false $catalogPath
    # A new installation at the original path must never be treated as an interrupted duplicate.
    $destManifest=Get-Content -LiteralPath (Join-Path $newClean '.updainium-portable.json') -Raw|ConvertFrom-Json
    $stage=Join-Path $root ('.updainium-move-'+$destManifest.directoryKey)
    Remove-Item -LiteralPath (Join-Path $stage 'reclaim.done')
    # A missing completion receipt must be recoverable from the unchanged,
    # persisted one-tree plan; no JSON round-trip may change its revision.
    $recovery=Run-Operation reclaim-preview '' '' $oldClean $false '' 'App.exe' '' 1 '' $newClean $false $catalogPath
    Assert ($recovery.recovering -and $recovery.revision -ceq $review.revision -and $recovery.files -eq 0) 'Completed deletion receipts did not recover'
    $null=Run-Operation reclaim-commit '' '' $oldClean $false '' 'App.exe' '' 1 '' $newClean $false $catalogPath $review.revision
    Assert (Test-Path -LiteralPath (Join-Path $stage 'reclaim.done')) 'Completion receipt not restored'
    Remove-Item -LiteralPath (Join-Path $stage 'reclaim.done')
    $null=Install-ReclaimFixture $v2 'v2' $oldClean
    # Even a harmless change to serialized bytes must invalidate the journal.
    $pendingPath=Join-Path $stage 'reclaim.pending'
    $pendingBytes=[IO.File]::ReadAllBytes($pendingPath)
    try {
        [IO.File]::AppendAllText($pendingPath,' ')
        Run-Operation reclaim-commit '' '' $oldClean $true '' 'App.exe' 'Original relocation plan changed' 1 '' $newClean $false $catalogPath $review.revision
        Assert (Test-Path -LiteralPath (Join-Path $oldClean 'App.exe')) 'Modified journal authorized deletion'
    } finally {[IO.File]::WriteAllBytes($pendingPath,$pendingBytes)}
    Run-Operation reclaim-commit '' '' $oldClean $true '' 'App.exe' 'reappeared' 1 '' $newClean $false $catalogPath $review.revision
    Assert ((Run-Operation status '' '' $oldClean).version -eq 'v2') 'Stale recovery authorization deleted a new installation'
    # The pending plan must also round-trip multiple independent owned trees.
    $sourceUrl='https://github.com/example/reclaim-multiple';$sourceId='reclaim-multiple'
    $oldMulti=Join-Path $root 'MultiOld';$newMulti=Join-Path $root 'MultiNew'
    $null=Install-ReclaimFixture $v1 'v1' $oldMulti
    $null=Install-ReclaimFixture $v2 'v2' $oldMulti
    $null=Run-Operation relocate '' '' $oldMulti $false '' 'App.exe' '' 1 '' $newMulti
    @{version=1;sources=@(@{id=$sourceId;url=$sourceUrl;portableDirectory=$newMulti})}|ConvertTo-Json -Depth 5|Set-Content -LiteralPath $catalogPath -Encoding UTF8
    $oldManifest=Get-Content -LiteralPath (Join-Path $oldMulti '.updainium-portable.json') -Raw|ConvertFrom-Json
    $newManifest=Get-Content -LiteralPath (Join-Path $newMulti '.updainium-portable.json') -Raw|ConvertFrom-Json
    $oldPrevious=Join-Path $root ('.updainium-previous-'+$oldManifest.directoryKey)
    $newPrevious=Join-Path $root ('.updainium-previous-'+$newManifest.directoryKey)
    Assert-ReclaimFixtureAcl @($oldMulti,$newMulti,$oldPrevious,$newPrevious)
    $multiReview=Run-Operation reclaim-preview '' '' $oldMulti $false '' 'App.exe' '' 1 '' $newMulti $false $catalogPath
    if ($ReclaimOnly) { Assert ($multiReview.files -eq 4) 'Both standalone ownership trees must be reviewed' }
    else { Assert ($multiReview.files -ge 5) 'Multiple original trees were not reviewed' }
    $null=Run-Operation reclaim-commit '' '' $oldMulti $false '' 'App.exe' '' 1 '' $newMulti $false $catalogPath $multiReview.revision
    Assert (!(Test-Path -LiteralPath $oldMulti) -and !(Test-Path -LiteralPath $oldPrevious)) 'Multi-tree reclamation left originals'
    $multiStage=Join-Path $root ('.updainium-move-'+$newManifest.directoryKey)
    Remove-Item -LiteralPath (Join-Path $multiStage 'reclaim.done')
    $multiRecovery=Run-Operation reclaim-preview '' '' $oldMulti $false '' 'App.exe' '' 1 '' $newMulti $false $catalogPath
    Assert ($multiRecovery.recovering -and $multiRecovery.revision -ceq $multiReview.revision -and $multiRecovery.files -eq 0) 'Multi-tree receipts did not recover'
    $null=Run-Operation reclaim-commit '' '' $oldMulti $false '' 'App.exe' '' 1 '' $newMulti $false $catalogPath $multiReview.revision
    $multiState=Run-Operation status '' '' $newMulti
    Assert ($multiState.version -eq 'v2' -and $multiState.rollback) 'Reclamation lost relocated rollback'
    Assert ((Run-Operation rollback '' '' $newMulti).version -eq 'v1') 'Relocated rollback did not survive reclamation'
    if ($ReclaimOnly) { Write-Output 'Portable reclamation checks passed.' }
    else { Write-Output 'Portable integration checks passed.' }
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
    Remove-Item Env:UPDAINIUM_PORTABLE_INPUT -ErrorAction SilentlyContinue
}
exit 0
