$ErrorActionPreference = 'Stop'
# Windows PowerShell must use its own built-in modules, not a parent pwsh module path.
$env:PSModulePath = [IO.Path]::Combine($PSHOME, 'Modules')
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$ProgressPreference = 'SilentlyContinue'
$inputData = ConvertFrom-Json $env:UPDAINIUM_PORTABLE_INPUT
$marker = '.updainium-portable.json'
function Fail([string]$message) { throw $message }
function Check-Name([string]$name) {
    $stem = ($name.Split('.')[0]).TrimEnd(' ')
    if (!$name -or $name.Length -gt 255 -or $name -match '[<>:"/\\|?*\x00-\x1f\x7f-\x9f]' -or $name -match '[ .]$' -or
        $stem -match '^(CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|COM[0-9¹²³]|LPT[0-9¹²³])$' -or $name -in @('.', '..')) {
        Fail "Unsafe Windows path component: $name"
    }
}
function Relative-Path([string]$value) {
    $value = $value.Replace('/', '\')
    $parts = $value.Split('\')
    if ($value.Length -gt 4096 -or $parts.Count -gt 128) { Fail 'Portable path budget exceeded.' }
    foreach ($part in $parts) { Check-Name $part }
    if ($parts[0] -ieq $marker) { Fail 'Reserved manifest filename.' }
    return $value
}
function Check-Item([string]$path) {
    try { $item = Get-Item -LiteralPath $path -Force -ErrorAction Stop }
    catch [System.Management.Automation.ItemNotFoundException] { return $null }
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { Fail "Reparse points are not supported: $path" }
    return $item
}
function Check-Ancestors([string]$path) {
    $current = $path
    while ($current) {
        $item = Check-Item $current
        if ($item -and !$item.PSIsContainer) { Fail "Not a directory: $current" }
        $next = [IO.Path]::GetDirectoryName($current)
        if ($next -eq $current) { break }
        $current = $next
    }
}
function Read-BoundedText([string]$path,[int]$limit) {
    Check-Ancestors ([IO.Path]::GetDirectoryName($path))
    $item=Check-Item $path
    if(!$item -or $item.PSIsContainer -or $item.Length -gt $limit){Fail 'Invalid or oversized portable metadata.'}
    $stream=[IO.File]::Open($path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    try{
        if($stream.Length -gt $limit -or $stream.Length -ne $item.Length){Fail 'Portable metadata changed or exceeds its size limit.'}
        $bytes=New-Object byte[] ([int]$stream.Length)
        $offset=0
        while($offset -lt $bytes.Length){
            $n=$stream.Read($bytes,$offset,$bytes.Length-$offset)
            if($n -le 0){Fail 'Portable metadata changed while being read.'}
            $offset+=$n
        }
        if($stream.ReadByte() -ne -1){Fail 'Portable metadata grew while being read.'}
        $text=[Text.UTF8Encoding]::new($false,$true).GetString($bytes)
        # Windows PowerShell legacy JSON files can contain a UTF-8 BOM.
        if($text.Length -and $text[0] -eq [char]0xfeff){$text=$text.Substring(1)}
        return $text
    }finally{$stream.Dispose()}
}
function Managed-Siblings([string]$parent,[string]$prefix) {
    if(!(Check-Item $parent)){return}
    Check-Ancestors $parent
    $clock=[Diagnostics.Stopwatch]::StartNew();$count=0;$matches=0
    foreach($path in [IO.Directory]::EnumerateFileSystemEntries($parent)){
        $count++
        if($count -gt 100000 -or $clock.Elapsed.TotalSeconds -gt 30){Fail 'Portable sibling inventory budget exceeded.'}
        if(![IO.Path]::GetFileName($path).StartsWith($prefix,[StringComparison]::OrdinalIgnoreCase)){continue}
        $matches++
        if($matches -gt 32){Fail 'Too many portable recovery copies; review the managed directory.'}
        $entry=Check-Item $path
        if(!$entry -or !$entry.PSIsContainer){Fail 'Invalid portable recovery directory.'}
        $entry
    }
}
function Safe-Entries([string]$root) {
    $item = Check-Item $root
    if (!$item -or !$item.PSIsContainer) { Fail "Missing directory: $root" }
    $stack=New-Object 'System.Collections.Generic.Stack[string]'
    $stack.Push($root)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $count=0
    while($stack.Count){
        $folder=$stack.Pop()
        Check-Ancestors $folder
        foreach($path in [IO.Directory]::EnumerateFileSystemEntries($folder)){
            $count++
            if($count -gt 100000 -or $clock.Elapsed.TotalSeconds -gt 60){Fail 'Portable tree inventory budget exceeded.'}
            $child=Check-Item $path
            if(!$child){Fail 'Portable tree changed during inspection.'}
            $relative=Rel $root $child.FullName
            if($relative.Length -gt 4096 -or $relative.Split('\').Count -gt 128){Fail 'Portable path budget exceeded.'}
            $child
            if($child.PSIsContainer){$stack.Push($child.FullName)}
        }
    }
}
function Safe-Tree([string]$root) { Safe-Entries $root | Where-Object { !$_.PSIsContainer } }
function Hash([string]$path) {
    $stream = [IO.File]::Open($path, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
    try {
        $sha = [Security.Cryptography.SHA256]::Create()
        try {
            if($stream.Length -gt 16GB){Fail 'Portable file exceeds hash budget.'}
            $clock=[Diagnostics.Stopwatch]::StartNew()
            $buffer=New-Object byte[] 65536
            while(($n=$stream.Read($buffer,0,$buffer.Length)) -gt 0){
                if($clock.Elapsed.TotalSeconds -gt 120){Fail 'Portable file hash timed out.'}
                $null=$sha.TransformBlock($buffer,0,$n,$buffer,0)
            }
            $null=$sha.TransformFinalBlock($buffer,0,0)
            return [BitConverter]::ToString($sha.Hash).Replace('-','')
        } finally { $sha.Dispose() }
    } finally { $stream.Dispose() }
}
function Rel([string]$root, [string]$path) { $path.Substring($root.Length + 1) }
function Same-Source([string]$left, [string]$right) {
    if ($left -match '^https://github\.com/' -and $right -match '^https://github\.com/') {
        return $left -ieq $right
    }
    return $left -ceq $right
}
function Read-Manifest([string]$root,[string]$expectedDirectoryKey=$key) {
    $item = Check-Item $root
    if (!$item) { return $null }
    if (!$item.PSIsContainer) { Fail 'The installation path is not a folder.' }
    $file = Join-Path $root $marker
    if (!(Test-Path -LiteralPath $file)) {
        $items=[IO.Directory]::EnumerateFileSystemEntries($root).GetEnumerator()
        try{if($items.MoveNext()){Fail "Folder is not empty and is not owned by Updainium: $root"}}finally{$items.Dispose()}
        return $null
    }
    $manifestItem = Check-Item $file
    if (!$manifestItem -or $manifestItem.PSIsContainer -or $manifestItem.Length -gt 16MB) { Fail 'Invalid or oversized portable manifest.' }
    $m = (Read-BoundedText $file 16MB) | ConvertFrom-Json
    $sameSource = if ($m.sourceUrl) { Same-Source $m.sourceUrl $inputData.sourceUrl } else { $m.sourceId -ceq $inputData.sourceId }
    if ($m.schema -ne 1 -or !$sameSource -or ($m.directoryKey -and $m.directoryKey -cne $expectedDirectoryKey)) {
        Fail 'The folder belongs to a different portable application or installation path.'
    }
    if ([bool]$m.version -ne [bool]$m.executable) { Fail 'Invalid portable manifest version.' }
    if ($m.packageFormat -and $m.packageFormat -notin @('zip','exe')) { Fail 'Invalid portable manifest package format.' }
    if ($m.packageFormat -eq 'exe' -and $m.version -and (@($m.files).Count -ne 1 -or $m.executable -match '[\\/]')) { Fail 'Invalid standalone manifest.' }
    if (@($m.files).Count -gt 100000) { Fail 'Portable manifest file limit exceeded.' }
    $seen = @{}
    foreach ($f in $m.files) {
        $relative = Relative-Path ([string]$f.path)
        if ($seen.ContainsKey($relative) -or $f.sha256 -notmatch '^[a-fA-F0-9]{64}$') { Fail 'Invalid portable manifest file entry.' }
        $seen[$relative] = $true
    }
    if ($m.executable) {
        $executable = Relative-Path ([string]$m.executable)
        if ($executable -notmatch '\.exe$' -or !$seen.ContainsKey($executable)) { Fail 'Invalid manifest executable.' }
    }
    return $m
}
function Write-Manifest([string]$root, $manifest) {
    $json = ConvertTo-Json -InputObject $manifest -Depth 6 -Compress
    $stream=[IO.File]::Open((Join-Path $root $marker),[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try{$bytes=[Text.UTF8Encoding]::new($false).GetBytes($json);$stream.Write($bytes,0,$bytes.Length);$stream.Flush($true)}finally{$stream.Dispose()}
}
function Copy-Safe([string]$from, [string]$to) {
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to)) | Out-Null
    [IO.File]::Copy($from, $to, $false)
    Flush-File $to
}
function Flush-File([string]$path) {
    $item=Check-Item $path
    if(!$item -or $item.PSIsContainer){Fail "Cannot verify staged file before flushing: $path"}
    $stream=[IO.File]::Open($path,[IO.FileMode]::Open,[IO.FileAccess]::ReadWrite,[IO.FileShare]::Read)
    try{$stream.Flush($true)}finally{$stream.Dispose()}
}
# Assign the current user's ownership only to freshly created transaction objects.
# Elevated Windows tokens may otherwise default new files to the Administrators group.
function Set-StagedCurrentOwner([string]$path,[bool]$directory) {
    if($path -ine $stage -and !$path.StartsWith($stage+'\',[StringComparison]::OrdinalIgnoreCase)){Fail 'Owner adjustment is restricted to transaction staging.'}
    Check-Ancestors ([IO.Path]::GetDirectoryName($path))
    $item=Check-Item $path
    if(!$item -or [bool]$item.PSIsContainer -ne $directory){Fail 'Staged ownership target changed.'}
    $null=[UpdainiumNativeMetadata]::Verify($path,$directory)
    $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User
    $before=Get-Acl -LiteralPath $path
    if($before.GetOwner([Security.Principal.SecurityIdentifier]).Value -ceq $sid.Value){return}
    $sections=[Security.AccessControl.AccessControlSections]::Group -bor [Security.AccessControl.AccessControlSections]::Access
    $policy=$before.GetSecurityDescriptorSddlForm($sections)
    $icacls=Join-Path $env:SystemRoot 'System32\icacls.exe'
    $result=& $icacls $path /setowner ('*'+$sid.Value) /Q
    if($LASTEXITCODE -ne 0){Fail "Cannot assign private staged ownership: $result"}
    $after=Get-Acl -LiteralPath $path
    if($after.GetOwner([Security.Principal.SecurityIdentifier]).Value -cne $sid.Value -or $after.GetSecurityDescriptorSddlForm($sections) -cne $policy){Fail 'Staged ownership adjustment altered access policy.'}
}
function Compare-UserSecurity([string]$source,[string]$target,[bool]$directory) {
    $null=[UpdainiumNativeMetadata]::Verify($source,$directory)
    $null=[UpdainiumNativeMetadata]::Verify($target,$directory)
    $before=Get-Acl -LiteralPath $source
    $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User
    if($before.GetOwner([Security.Principal.SecurityIdentifier]).Value -ceq $sid.Value){Set-StagedCurrentOwner $target $directory}
    $after=Get-Acl -LiteralPath $target
    if(!$before -or !$after -or $before.Sddl -cne $after.Sddl){Fail "User-data access metadata differs at $source. The original installation remains unchanged; review ownership and permissions before retrying."}
}
function Preserve-Data([string]$old, $manifest, [string]$stage) {
    if (!$manifest) { return }
    Initialize-ReclaimMetadata
    $null=[UpdainiumNativeMetadata]::Verify($old,$true)
    Compare-UserSecurity $old $stage $true
    $owned = @{}
    foreach ($f in $manifest.files) { $owned[[string]$f.path] = [string]$f.sha256 }
    foreach ($f in @(Safe-Entries $old)) {
        $relative = Rel $old $f.FullName
        $null=[UpdainiumNativeMetadata]::Verify($f.FullName,$f.PSIsContainer)
        if ($relative -ieq $marker) { continue }
        $null = Relative-Path $relative
        $target = Join-Path $stage $relative
        if ($f.PSIsContainer) {
            if (Test-Path -LiteralPath $target -PathType Leaf) { Fail "Package conflicts with an existing folder: $relative" }
            [IO.Directory]::CreateDirectory($target) | Out-Null
            Compare-UserSecurity $f.FullName $target $true
            continue
        }
        $hash = Hash $f.FullName
        if ($owned.ContainsKey($relative) -and $owned[$relative] -eq $hash) {
            $replacement=Check-Item $target
            if($replacement -and !$replacement.PSIsContainer){
                Compare-UserSecurity $f.FullName $target $false
            } else {
                $null=Reclaim-Metadata $f.FullName $false
            }
            continue
        }
        if (Test-Path -LiteralPath $target) {
            if (!(Test-Path -LiteralPath $target -PathType Leaf) -or (Hash $target) -ne $hash) {
                Fail "Update would overwrite a user-created or modified file: $relative. Move it aside or back it up first."
            }
        } else { Copy-Safe $f.FullName $target }
        if ((Hash $target) -ine $hash -or (Hash $f.FullName) -ine $hash){Fail "User data changed during staging: $relative"}
        Compare-UserSecurity $f.FullName $target $false
    }
}
function Extract-Zip([string]$archive, [string]$stage, [string]$expectedHash) {
    if (!$env:UPDAINIUM_EXTRACTOR) { Fail 'Native ZIP extractor is unavailable.' }
    $startInfo = [Diagnostics.ProcessStartInfo]::new()
    $startInfo.FileName = $env:UPDAINIUM_EXTRACTOR
    $startInfo.Arguments = '--internal-extract-zip'
    $startInfo.UseShellExecute = $false
    $startInfo.CreateNoWindow = $true
    $startInfo.RedirectStandardError = $true
    $startInfo.EnvironmentVariables['UPDAINIUM_ZIP_ARCHIVE'] = $archive
    $startInfo.EnvironmentVariables['UPDAINIUM_ZIP_STAGE'] = $stage
    $startInfo.EnvironmentVariables['UPDAINIUM_ZIP_SHA256'] = $expectedHash
    $process = [Diagnostics.Process]::Start($startInfo)
    try {
        $message = $process.StandardError.ReadToEnd().Trim()
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) {
            if (!$message) { $message = "Native ZIP extraction exited with code $($process.ExitCode)." }
            Fail $message
        }
    } finally { $process.Dispose() }
}
function Choose-Executable([string]$root, [string]$requested, $old) {
    if (!$requested -and $old -and $old.executable -and (Test-Path -LiteralPath (Join-Path $root $old.executable) -PathType Leaf)) { $requested = $old.executable }
    if ($requested) {
        $relative = Relative-Path $requested
        if ($relative -notmatch '\.exe$' -or !(Test-Path -LiteralPath (Join-Path $root $relative) -PathType Leaf)) { Fail "Executable not found in package: $relative" }
        return $relative
    }
    $all = @(Safe-Tree $root | Where-Object { $_.Extension -ieq '.exe' })
    $repo = ([Uri]$inputData.sourceUrl).AbsolutePath.TrimEnd('/').Split('/')[-1] -replace '\.git$', ''
    $short = $repo -replace '[-_.](desktop|app|gui|windows|win|portable)$', ''
    $names = @($repo, $short) | ForEach-Object { ($_ -replace '[^a-zA-Z0-9]', '').ToLowerInvariant() } | Where-Object { $_ }
    $named = @($all | Where-Object { $names -contains (($_.BaseName -replace '[^a-zA-Z0-9]', '').ToLowerInvariant()) })
    if ($named.Count -eq 1) { return (Rel $root $named[0].FullName) }
    if ($named.Count -eq 0) {
        $top = @($all | Where-Object { $_.DirectoryName -ieq $root })
        if ($top.Count -eq 1 -and $top[0].BaseName -notmatch '^(crashpad_handler|elevate|update|updater|uninstall|unins\d*|setup)$') { return (Rel $root $top[0].FullName) }
        if ($all.Count -eq 1 -and $all[0].BaseName -notmatch '^(crashpad_handler|elevate|update|updater|uninstall|unins\d*|setup)$') { return (Rel $root $all[0].FullName) }
    }
    $examples = @($all | Select-Object -First 12 | ForEach-Object { Rel $root $_.FullName }) -join '; '
    if (!$examples) { Fail 'No EXE found in the ZIP archive.' }
    Fail "No unique EXE found. Specify the executable path relative to the extracted folder. Candidates: $examples"
}
function Initialize-ProcessPath {
    if ('Updainium.ProcessPath' -as [type]) { return }
    Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
namespace Updainium {
    public static class ProcessPath {
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern SafeFileHandle CreateFileW(string path, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern uint GetFinalPathNameByHandleW(SafeFileHandle file, StringBuilder path, uint size, uint flags);
        public static string Final(string path) {
            using (var file = CreateFileW(path, 0x80, 7, IntPtr.Zero, 3, 0x02000000, IntPtr.Zero)) {
                if (file.IsInvalid) return null;
                var output = new StringBuilder(32768);
                uint length = GetFinalPathNameByHandleW(file, output, (uint)output.Capacity, 0);
                if (length == 0 || length >= output.Capacity) return null;
                string result = output.ToString();
                return result.StartsWith(@"\\?\") ? result.Substring(4) : result;
            }
        }
    }
}
'@
}
function Known-ProcessNames([string]$root,[string]$expectedDirectoryKey=$key) {
    $names = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    if (!(Check-Item $root)) { return ,$names }
    if (Check-Item (Join-Path $root $marker)) {
        $manifest = Read-Manifest $root $expectedDirectoryKey
        foreach ($entry in @($manifest.files)) {
            $name = [IO.Path]::GetFileName([string]$entry.path)
            if ($name -match '\.exe$') { $null = $names.Add($name) }
        }
    } else {
        foreach ($entry in @(Safe-Tree $root | Where-Object { $_.Extension -ieq '.exe' })) {
            $null = $names.Add($entry.Name)
        }
    }
    return ,$names
}
# Classify a single process using reviewed names only for unresolved identity.
# A same-name executable at a confirmed different path is not a match.
function Classify-PortableProcess([string]$root,[string]$canonicalRoot,$names,[string]$name,[string]$path,[scriptblock]$resolve) {
    $plausible = $names.Contains($name)
    if (!$plausible -and $name -match '^(.{1,6})~[0-9]+\.exe$') {
        $prefix = $Matches[1]
        $plausible = @($names | Where-Object { (($_ -replace '[^a-zA-Z0-9.]','')).StartsWith($prefix,[StringComparison]::OrdinalIgnoreCase) }).Count -gt 0
    }
    if (!$path) { if ($plausible) { return 'unknown' } else { return 'unrelated' } }
    $normalized = $path
    if ($normalized.StartsWith('\\?\')) { $normalized = $normalized.Substring(4) }
    if ($normalized.StartsWith($root + '\',[StringComparison]::OrdinalIgnoreCase) -or
        $normalized.StartsWith($canonicalRoot + '\',[StringComparison]::OrdinalIgnoreCase)) { return 'running' }
    # Resolve known executable names and short/device aliases using a read-only
    # native handle. Do not equate inaccessible identity with confirmed absence.
    if (!$plausible -and $normalized -notmatch '~[0-9]+' -and $normalized -match '^[A-Za-z]:\\') { return 'unrelated' }
    $resolved = & $resolve $path
    if (!$resolved) { if ($plausible) { return 'unknown' } else { return 'unrelated' } }
    if ($resolved.StartsWith($canonicalRoot + '\',[StringComparison]::OrdinalIgnoreCase)) { return 'running' }
    return 'unrelated'
}
function Running-Processes([string]$root,[string]$expectedDirectoryKey=$key) {
    Initialize-ProcessPath
    $canonicalRoot = $root
    if (Check-Item $root) {
        $canonicalRoot = [Updainium.ProcessPath]::Final($root)
        if (!$canonicalRoot) { Fail 'Cannot confirm the managed process root identity.' }
    }
    $names = Known-ProcessNames $root $expectedDirectoryKey
    Add-Type -AssemblyName System.Management
    $searcher = [System.Management.ManagementObjectSearcher]::new('SELECT Name, ExecutablePath, ProcessId FROM Win32_Process')
    $searcher.Options.Timeout = [TimeSpan]::FromSeconds(5)
    $known = New-Object 'System.Collections.Generic.List[object]'
    $unknown = $false
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $count = 0
    try {
        $processes = $searcher.Get()
        try {
            foreach ($process in $processes) {
                try {
                    $count++
                    if ($count -gt 32768 -or $clock.Elapsed.TotalSeconds -gt 10) { Fail 'Portable process inventory incomplete.' }
                    $path = [string]$process['ExecutablePath']
                    $name = [string]$process['Name']
                    $state = Classify-PortableProcess $root $canonicalRoot $names $name $path { param($value) [Updainium.ProcessPath]::Final($value) }
                    if ($state -eq 'running') {
                        $observed = [Updainium.ProcessPath]::Final($path)
                        if (!$observed) { $observed = $path }
                        $known.Add([PSCustomObject]@{ name = $name; path = $observed; id = [uint32]$process['ProcessId'] })
                    } elseif ($state -eq 'unknown') { $unknown = $true }
                } finally { $process.Dispose() }
            }
        } finally { $processes.Dispose() }
    } finally { $searcher.Dispose() }
    if ($unknown -and !$known.Count) { Fail 'Cannot confirm that the managed portable application is stopped; a possible process has an inaccessible executable path.' }
    $known
}
function Assert-Stopped([string]$root,[string]$expectedDirectoryKey=$key) {
    $running = @(Running-Processes $root $expectedDirectoryKey)
    if ($running.Count) { Fail "Close the portable application before modifying it: $($running[0].name)" }
}
function Remove-OwnedTree([string]$root) {
    if (Test-Path -LiteralPath $root) { $null = @(Safe-Entries $root); [IO.Directory]::Delete($root, $true) }
}
function Snapshot-Path([string]$id) {
    if ($id -notmatch '^[0-9]{19}-[a-f0-9]{32}$') { Fail 'Invalid rollback snapshot ID.' }
    return Join-Path $parent ('.updainium-snapshot-' + $key + '-' + $id)
}
function Snapshot-List {
    $prefix = '.updainium-snapshot-' + $key + '-'
    if (!(Check-Item $parent)) { return }
    foreach ($entry in @(Managed-Siblings $parent $prefix | Sort-Object Name -Descending)) {
        $id = $entry.Name.Substring($prefix.Length)
        $path = Snapshot-Path $id
        $manifest = Read-Manifest $path
        if (!$manifest -or !$manifest.version) { Fail 'Unrecognized portable rollback snapshot.' }
        [PSCustomObject]@{ id = $id; version = [string]$manifest.version; path = $path }
    }
}
function Get-RedundantTreePlan([string]$candidate, [string]$live) {
    try {
        $m=Read-Manifest $candidate
        if(!$m -or !(Check-Item $live)){return $null}
        Initialize-ReclaimMetadata
        Assert-Stopped $candidate
        $rootMetadata=Reclaim-Metadata $candidate $true
        $owned=@{};$ownedDirs=@{}
        foreach($file in $m.files){
            $rel=Relative-Path ([string]$file.path)
            $owned[$rel]=[string]$file.sha256
            $d=[IO.Path]::GetDirectoryName($rel)
            while($d){$ownedDirs[$d]=$true;$d=[IO.Path]::GetDirectoryName($d)}
        }
        $clock=[Diagnostics.Stopwatch]::StartNew()
        $count=0;$bytes=0L
        $entries=@(foreach($file in @(Safe-Entries $candidate)){
            $count++
            if($count -gt 100000 -or $clock.Elapsed.TotalSeconds -gt 30){return $null}
            $rel=Rel $candidate $file.FullName
            $isDir=[bool]$file.PSIsContainer
            $meta=Reclaim-Metadata $file.FullName $isDir
            $hash=if($isDir){''}else{Hash $file.FullName}
            if(!$isDir){$bytes += [long]$file.Length;if($bytes -gt 8GB){return $null}}
            $package=if($isDir){$ownedDirs.ContainsKey($rel)}else{$rel -ieq $marker -or ($owned.ContainsKey($rel) -and $hash -ieq $owned[$rel])}
            if(!$package){
                $null=Relative-Path $rel
                $target=Join-Path $live $rel
                Check-Ancestors ([IO.Path]::GetDirectoryName($target))
                $item=Check-Item $target
                if(!$item -or [bool]$item.PSIsContainer -ne $isDir){return $null}
                Reclaim-CompareMetadata $file.FullName $target $isDir
                if(!$isDir){
                    $bytes += [long]$item.Length
                    if($bytes -gt 8GB -or (Hash $target) -ine $hash){return $null}
                }
            }
            [PSCustomObject]@{path=$rel;directory=$isDir;hash=$hash;metadata=$meta;package=$package}
        })
        return @{entries=$entries;rootMetadata=$rootMetadata}
    } catch {return $null}
}
function Remove-RedundantTree([string]$candidate,[string]$live,$plan){
    Assert-Stopped $candidate
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $remove=@($plan.entries|Where-Object {!$_.directory -and $_.path -ine $marker})
    $remove+=@($plan.entries|Where-Object {$_.directory}|Sort-Object {$_.path.Length} -Descending)
    $remove+=@($plan.entries|Where-Object {$_.path -ieq $marker})
    foreach($e in $remove){
        if($clock.Elapsed.TotalSeconds -gt 60){Fail 'Retirement cleanup time budget exceeded.'}
        $path=Join-Path $candidate $e.path
        Check-Ancestors ([IO.Path]::GetDirectoryName($path))
        if((Reclaim-Metadata $path $e.directory) -cne $e.metadata){Fail 'Retirement metadata changed.'}
        if(!$e.directory -and (Hash $path) -cne $e.hash){Fail 'Retirement file changed.'}
        if(!$e.package){
            $target=Join-Path $live $e.path
            Check-Ancestors ([IO.Path]::GetDirectoryName($target))
            Reclaim-CompareMetadata $path $target $e.directory
            if(!$e.directory -and (Hash $target) -cne $e.hash){Fail 'Duplicate recovery data changed.'}
        }
        if($e.directory){[IO.Directory]::Delete($path,$false)}
        else{
            if($e.path -ieq $marker -and @([IO.Directory]::EnumerateFileSystemEntries($candidate)).Count -ne 1){Fail 'Additional recovery data remains protected.'}
            [IO.File]::Delete($path)
        }
    }
    if((Reclaim-Metadata $candidate $true) -cne $plan.rootMetadata){Fail 'Retired root metadata changed.'}
    [IO.Directory]::Delete($candidate,$false)
}
function Preserve-RecoveryTree([string]$candidate) {
    if (!(Check-Item $candidate)) { return }
    $null = Read-Manifest $candidate
    $id = [DateTime]::UtcNow.Ticks.ToString('D19') + '-' + [Guid]::NewGuid().ToString('N')
    $destination = Join-Path $parent ('.updainium-preserved-' + $key + '-' + $id)
    [IO.Directory]::Move($candidate, $destination)
}
function Retire-Safely([string]$candidate, [string]$live) {
    if (!(Check-Item $candidate)) { return }
    $plan=Get-RedundantTreePlan $candidate $live
    if(!$plan){Preserve-RecoveryTree $candidate;return}
    try{Remove-RedundantTree $candidate $live $plan}
    catch{
        if(Check-Item $candidate){
            if(Check-Item (Join-Path $candidate $marker)){Preserve-RecoveryTree $candidate}
            else{Fail 'Retirement cleanup requires manual reconciliation; remaining files are protected.'}
        }
    }
}
function Prune-Snapshots([int]$retention, [string]$backup, [int]$budgetGiB, [string]$live) {
    $primary = Read-Manifest $backup
    $keep = $retention - [int][bool]($primary -and $primary.version)
    $snapshots = @(Snapshot-List)
    $bytes = 0L
    if ($primary -and $primary.version) { foreach ($file in @(Safe-Tree $backup)) { $bytes += [long]$file.Length } }
    $count = 0
    foreach ($entry in $snapshots) {
        $null = Read-Manifest $entry.path
        $size = 0L
        foreach ($file in @(Safe-Tree $entry.path)) { $size += [long]$file.Length }
        if ($count -ge $keep -or ($bytes + $size) -gt ([long]$budgetGiB * 1GB)) { Retire-Safely $entry.path $live }
        else { $count++; $bytes += $size }
    }
}
function State([string]$root, [string]$backup) {
    $m = Read-Manifest $root
    $previous = Read-Manifest $backup
    $executable = $null
    $version = $null
    if ($m -and $m.version -and $m.executable) {
        $version = [string]$m.version
        $path = Join-Path $root (Relative-Path $m.executable)
        # Reject reparse points along the actual launch path, not just its root.
        Check-Ancestors ([IO.Path]::GetDirectoryName($path))
        $item = Check-Item $path
        if ($item -and !$item.PSIsContainer) { $executable = $path }
    }
    $snapshots = @()
    if ($previous -and $previous.version) { $snapshots += @{ id = 'previous'; version = [string]$previous.version } }
    $snapshots += @(Snapshot-List | ForEach-Object { @{ id = $_.id; version = $_.version } })
    $preservedPrefix = '.updainium-preserved-' + $key + '-'
    $protected = if (Check-Item $parent) { @(Managed-Siblings $parent $preservedPrefix).Count } else { 0 }
    return @{ version = $version; executable = $executable; rollback = [bool]$snapshots.Count; snapshots = @($snapshots); cleanupPending = $protected }
}
function Test-PackageIntact([string]$root, $manifest) {
    if (!$manifest -or !$manifest.version -or !$manifest.executable) { return $false }
    $null = @(Safe-Entries $root)
    foreach ($f in $manifest.files) {
        $path = Join-Path $root (Relative-Path $f.path)
        if (!(Test-Path -LiteralPath $path -PathType Leaf) -or (Hash $path) -ne $f.sha256) { return $false }
    }
    return $true
}
function Tree-SecurityEvidence([string]$path,[bool]$directory){
    $null=Check-Item $path
    $attributes=[UpdainiumNativeMetadata]::Verify($path,$directory)
    $acl=Get-Acl -LiteralPath $path
    if(!$acl -or !$acl.Sddl){Fail 'Portable access metadata cannot be verified.'}
    return ([string]$attributes+'|'+$acl.Sddl)
}
function Staged-TreeDigest([string]$root,[bool]$includeSecurity=$false) {
    if($includeSecurity){Initialize-ReclaimMetadata}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $bytes=0L
    $entries = @(Safe-Entries $root | ForEach-Object {
        if($includeSecurity){
            if($clock.Elapsed.TotalSeconds -gt 180){Fail 'Portable tree evidence time budget exceeded.'}
            if(!$_.PSIsContainer){$bytes += [long]$_.Length;if($bytes -gt 16GB){Fail 'Portable tree evidence size budget exceeded.'}}
        }
        $relative = Rel $root $_.FullName
        if ($relative -ceq $marker) {
            if ($_.PSIsContainer) { Fail 'Invalid manifest in staged tree.' }
        } else { $relative = Relative-Path $relative }
        $entry=[ordered]@{path=$relative;kind=$(if($_.PSIsContainer){'directory'}else{'file'});sha256=$(if($_.PSIsContainer){''}else{Hash $_.FullName})}
        if($includeSecurity){$entry['security']=Tree-SecurityEvidence $_.FullName ([bool]$_.PSIsContainer)}
        [pscustomobject]$entry
    } | Sort-Object -Property path -CaseSensitive)
    $raw = if($includeSecurity){
        if($clock.Elapsed.TotalSeconds -gt 180){Fail 'Portable tree evidence time budget exceeded.'}
        ConvertTo-Json -InputObject ([ordered]@{root=(Tree-SecurityEvidence $root $true);entries=$entries}) -Depth 5 -Compress
    }else{ConvertTo-Json -InputObject $entries -Depth 4 -Compress}
    $sha=[Security.Cryptography.SHA256]::Create()
    try{return [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($raw))).Replace('-','')}finally{$sha.Dispose()}
}
function Test-StagedManifest([string]$root,$manifest,[string]$operation) {
    if (!$manifest) { return $false }
    if ($operation -eq 'uninstall' -or (!$operation -and !$manifest.version)) {
        return (!$manifest.version -and !$manifest.executable -and @($manifest.files).Count -eq 0)
    }
    return (Test-PackageIntact $root $manifest)
}
function Recover-Transaction([string]$txn, [string]$root, [string]$backup) {
    $transaction = Check-Item $txn
    if (!$transaction) { return }
    if (!$transaction.PSIsContainer) { Fail 'Invalid portable transaction directory.' }
    $journalPath = Join-Path $txn 'transaction.json'
    $journalItem = Check-Item $journalPath
    if (!$journalItem) {
        $items = @(Get-ChildItem -LiteralPath $txn -Force | Select-Object -First 2)
        if ($items.Count -eq 1 -and $items[0].Name -ceq 'transaction.pending') {
            $pending = Check-Item $items[0].FullName
            if ($pending.PSIsContainer) { Fail 'Invalid pending portable journal.' }
            [IO.File]::Delete($pending.FullName)
        } elseif ($items.Count) { Fail 'Unrecognized portable transaction directory.' }
        [IO.Directory]::Delete($txn)
        return
    }
    if ($journalItem.PSIsContainer) { Fail 'Invalid portable transaction journal.' }
    $journal = (Read-BoundedText $journalPath 64KB) | ConvertFrom-Json
    $sameSource = if ($journal.sourceUrl) { Same-Source $journal.sourceUrl $inputData.sourceUrl } else { $journal.sourceId -ceq $inputData.sourceId }
    if ($journal.schema -ne 1 -or !$sameSource -or $journal.directoryKey -cne $key -or ($journal.operation -and $journal.operation -notin @('install','rollback','uninstall'))) {
        Fail 'Portable transaction belongs to a different application.'
    }
    foreach ($child in Get-ChildItem -LiteralPath $txn -Force) {
        if ($child.Name -notin @('transaction.json', 'stage', 'current', 'retired', 'discarded', 'ready')) { Fail 'Unexpected file in portable transaction.' }
    }
    $stage = Join-Path $txn 'stage'
    $current = Join-Path $txn 'current'
    $retired = Join-Path $txn 'retired'
    $discarded = Join-Path $txn 'discarded'
    $stageItem = Check-Item $stage
    $currentItem = Check-Item $current
    $retiredItem = Check-Item $retired
    $rootItem = Check-Item $root
    $readyPath = Join-Path $txn 'ready'
    $readyItem = Check-Item $readyPath
    if ($readyItem -and $readyItem.PSIsContainer) { Fail 'Invalid portable ready marker.' }
    if ($journal.snapshotId -and !$readyItem -and $currentItem) { Fail 'Portable transaction is missing its ready marker.' }
    foreach ($item in @($stageItem, $currentItem, $retiredItem)) {
        if ($item -and !$item.PSIsContainer) { Fail 'Invalid portable transaction layout.' }
    }
    if ($stageItem -or !$rootItem -or ($journal.snapshotId -and !$readyItem)) {
        # The staged tree was not promoted. Restore the original installation.
        if ($currentItem) {
            if ($rootItem) { Fail 'Ambiguous portable recovery: both current and original directories exist.' }
            $null = Read-Manifest $current
            [IO.Directory]::Move($current, $root)
        }
        if ($retiredItem) {
            if (Check-Item $backup) { Fail 'Ambiguous portable backup recovery.' }
            $null = Read-Manifest $retired
            [IO.Directory]::Move($retired, $backup)
        }
    } else {
        # The stage was promoted; verify its package before rotating or retiring original evidence.
        $promotedManifest = Read-Manifest $root
        if (!(Test-StagedManifest $root $promotedManifest ([string]$journal.operation))) { Fail "Promoted portable package integrity is uncertain. Original and recovery transaction remain protected: $txn" }
        if($journal.operation){
            if(!$readyItem){Fail "Promoted portable tree has no durability evidence."}
            $readyEvidence=(Read-BoundedText $readyPath 4KB)|ConvertFrom-Json
            if($readyEvidence.schema -notin @(2,3) -or $readyEvidence.digest -notmatch '^[a-fA-F0-9]{64}$' -or ($journal.readySchema -and $readyEvidence.schema -ne $journal.readySchema) -or (Staged-TreeDigest $root ($readyEvidence.schema -eq 3)) -ine $readyEvidence.digest){Fail "Promoted tree differs from the flushed staging evidence. Original and recovery transaction remain protected: $txn"}
            if($readyEvidence.schema -eq 3 -and $currentItem){
                if($readyEvidence.originalDigest -notmatch '^[a-fA-F0-9]{64}$' -or (Staged-TreeDigest $current $true) -ine $readyEvidence.originalDigest){Fail "Original portable tree changed during promotion. Recovery transaction remains protected: $txn"}
            }
        }
        if ($currentItem) {
            $oldManifest = Read-Manifest $current
            if (Test-PackageIntact $current $oldManifest) {
                if (Check-Item $backup) {
                    if ($retiredItem) { Fail 'Ambiguous portable backup rotation.' }
                    $null = Read-Manifest $backup
                    [IO.Directory]::Move($backup, $retired)
                }
                [IO.Directory]::Move($current, $backup)
            } else {
                if (Check-Item $discarded) { Fail 'Ambiguous portable cleanup.' }
                [IO.Directory]::Move($current, $discarded)
            }
        }
    }
    if (!$stageItem -and $rootItem -and $journal.snapshotId -and $readyItem) {
        $retention = [int]$journal.retention
        if ($retention -lt 1 -or $retention -gt 5) { Fail 'Invalid rollback retention in portable journal.' }
        $archived = Snapshot-Path ([string]$journal.snapshotId)
        if ((Check-Item $retired) -and $retention -gt 1) {
            $retiredManifest = Read-Manifest $retired
            if (Test-PackageIntact $retired $retiredManifest) {
                if (Check-Item $archived) { Fail 'Ambiguous portable snapshot recovery.' }
                [IO.Directory]::Move($retired, $archived)
            }
        }
        if ($journal.selectedSnapshot -and $journal.selectedSnapshot -ne 'previous') {
            $selected = Snapshot-Path ([string]$journal.selectedSnapshot)
            if (Check-Item $selected) {
                $null = Read-Manifest $selected
                Retire-Safely $selected $root
            }
        }
        $budgetGiB = if ($null -eq $journal.retentionBudgetGiB) { 16 } else { [int]$journal.retentionBudgetGiB }
        if ($budgetGiB -lt 1 -or $budgetGiB -gt 128) { Fail 'Invalid rollback storage budget in journal.' }
        Prune-Snapshots $retention $backup $budgetGiB $root
    }
    Remove-OwnedTree $stage
    foreach ($path in @($retired, $discarded)) { Retire-Safely $path $root }
    if ($readyItem) { [IO.File]::Delete($readyPath) }
    [IO.File]::Delete($journalPath)
    [IO.Directory]::Delete($txn)
}
function Move-Hash([string]$path) {
    $stream=[IO.File]::Open($path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    $sha=[Security.Cryptography.SHA256]::Create()
    try {
        $buffer=New-Object byte[] 65536
        while (($n=$stream.Read($buffer,0,$buffer.Length)) -gt 0) {
            if ($moveClock.Elapsed.TotalSeconds -gt 180) { Fail 'Relocation time limit exceeded.' }
            $null=$sha.TransformBlock($buffer,0,$n,$buffer,0)
        }
        $null=$sha.TransformFinalBlock($buffer,0,0)
        [BitConverter]::ToString($sha.Hash).Replace('-','')
    } finally {$stream.Dispose();$sha.Dispose()}
}
function Move-TextHash([string]$text) {
    $sha=[Security.Cryptography.SHA256]::Create()
    try {[BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($text))).Replace('-','')}finally{$sha.Dispose()}
}
function Move-Inventory([string]$folder) {
    Initialize-ReclaimMetadata
    Check-Ancestors $folder
    $null=[UpdainiumNativeMetadata]::Verify($folder,$true)
    $stack=New-Object 'System.Collections.Generic.Stack[string]'
    $stack.Push($folder);$count=0;$bytes=0L
    while($stack.Count){
        $dir=$stack.Pop();Check-Ancestors $dir
        foreach($path in [IO.Directory]::EnumerateFileSystemEntries($dir)){
            $count++
            if($count -gt 100000 -or $moveClock.Elapsed.TotalSeconds -gt 180){Fail 'Relocation inventory budget exceeded.'}
            $item=Check-Item $path
            if(!$item){Fail 'File disappeared during relocation.'}
            $null=[UpdainiumNativeMetadata]::Verify($item.FullName,[bool]$item.PSIsContainer)
            $rel=Rel $folder $item.FullName
            foreach($part in $rel.Split('\')){Check-Name $part}
            if($rel.Length -gt 4096 -or $rel.Split('\').Count -gt 32){Fail 'Relocation path budget exceeded.'}
            if($item.PSIsContainer){
                if($item.Name -like '.updainium-*'){Fail 'Nested managed work directory.'}
                $stack.Push($item.FullName)
                [PSCustomObject]@{path=$rel;kind='directory';bytes=0L;hash=''}
            }else{
                $bytes += [long]$item.Length
                if($bytes -gt 16GB){Fail 'Relocation size budget exceeded.'}
                [PSCustomObject]@{path=$rel;kind='file';bytes=[long]$item.Length;hash=(Move-Hash $item.FullName)}
            }
        }
    }
}
function Move-Json($value){ConvertTo-Json -InputObject $value -Depth 10 -Compress}
function Move-Verify([string]$folder,$item){
    $actual=@(Move-Inventory $folder)
    if($actual.Count -ne $item.entries.Count){Fail 'Relocation tree contains missing or unexpected entries.'}
    $expected=@{};foreach($e in $item.entries){if($expected.ContainsKey($e.path)){Fail 'Duplicate relocation path.'};$expected[$e.path]=$e}
    foreach($e in $actual){
        if(!$expected.ContainsKey($e.path) -or $expected[$e.path].kind -ne $e.kind){Fail 'Relocation tree layout changed.'}
        $hash=if($e.path -ieq $marker){Move-TextHash $item.manifest}else{$expected[$e.path].hash}
        if($e.kind -eq 'file' -and $hash -cne $e.hash){Fail "Relocation verification failed: $($e.path)"}
    }
}
function Move-CompareSecurity([string]$source,[string]$target,$entries){
    # Do not switch the catalog when a copy would change owner, group or DACL.
    # This deliberately excludes moves between incompatible security policies.
    if((Get-Acl -LiteralPath $source).Sddl -cne (Get-Acl -LiteralPath $target).Sddl){Fail 'Destination directory security differs; original remains protected.'}
    foreach($e in $entries){
        if($moveClock.Elapsed.TotalSeconds -gt 180){Fail 'Relocation security verification timed out.'}
        $from=Join-Path $source $e.path;$to=Join-Path $target $e.path
        Check-Ancestors ([IO.Path]::GetDirectoryName($from));Check-Ancestors ([IO.Path]::GetDirectoryName($to))
        $null=Check-Item $from;$null=Check-Item $to
        if((Get-Acl -LiteralPath $from).Sddl -cne (Get-Acl -LiteralPath $to).Sddl){Fail 'Destination file security differs; original remains protected.'}
    }
}
function Move-Stage([string]$folder,$item){
    Initialize-ReclaimMetadata
    $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User
    if(!(Check-Item $folder)){
        [IO.Directory]::CreateDirectory($folder)|Out-Null
        if((Get-Acl -LiteralPath $item.from).GetOwner([Security.Principal.SecurityIdentifier]).Value -ceq $sid.Value){Set-StagedCurrentOwner $folder $true}
    }
    Check-Ancestors $folder
    foreach($e in $item.entries){
        if($moveClock.Elapsed.TotalSeconds -gt 180){Fail 'Relocation time limit exceeded.'}
        $target=Join-Path $folder $e.path
        if($e.kind -eq 'directory'){
            if(!(Check-Item $target)){
                [IO.Directory]::CreateDirectory($target)|Out-Null
                if((Get-Acl -LiteralPath (Join-Path $item.from $e.path)).GetOwner([Security.Principal.SecurityIdentifier]).Value -ceq $sid.Value){Set-StagedCurrentOwner $target $true}
            }
            Check-Ancestors $target
            continue
        }
        Check-Ancestors ([IO.Path]::GetDirectoryName($target))
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target))|Out-Null
        if(!(Check-Item $target)){
            if($e.path -ieq $marker){
                $stream=[IO.File]::Open($target,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
                try{$data=[Text.UTF8Encoding]::new($false).GetBytes($item.manifest);$stream.Write($data,0,$data.Length);$stream.Flush($true)}finally{$stream.Dispose()}
            }else{[IO.File]::Copy((Join-Path $item.from $e.path),$target,$false)}
            if((Get-Acl -LiteralPath (Join-Path $item.from $e.path)).GetOwner([Security.Principal.SecurityIdentifier]).Value -ceq $sid.Value){Set-StagedCurrentOwner $target $false}
        }
        $hash=if($e.path -ieq $marker){Move-TextHash $item.manifest}else{$e.hash}
        if((Move-Hash $target) -cne $hash){Fail 'Staged copy is incomplete or modified. Original files are retained.'}
    }
    Move-Verify $folder $item
}
function Move-Plan([string]$root,[string]$backup,[string]$dest,[string]$destKey){
    $destParent=[IO.Path]::GetDirectoryName($dest)
        $plan=@(@{from=$root;target=$dest})
        if(Check-Item $backup){$plan+=@{from=$backup;target=(Join-Path $destParent ('.updainium-previous-'+$destKey))}}
        foreach($snapshot in @(Snapshot-List)){$plan+=@{from=$snapshot.path;target=(Join-Path $destParent ('.updainium-snapshot-'+$destKey+'-'+$snapshot.id))}}
        foreach($entry in @(Managed-Siblings $parent ('.updainium-preserved-'+$key+'-') | Sort-Object Name)){
            $suffix=$entry.Name.Substring(('.updainium-preserved-'+$key+'-').Length)
            if($suffix -notmatch '^[0-9]{19}-[a-f0-9]{32}$'){Fail 'Unrecognized recovery directory.'}
            $plan+=@{from=$entry.FullName;target=(Join-Path $destParent ('.updainium-preserved-'+$destKey+'-'+$suffix))}
        }
        if($plan.Count -gt 32){Fail 'Too many recovery copies.'}
        $planned=@();$total=0L;$count=0
        for($i=0;$i -lt $plan.Count;$i++){
            $item=$plan[$i];$manifest=Read-Manifest $item.from
            if(!$manifest){Fail 'Relocation ownership is not confirmed.'}
            $entries=@(Move-Inventory $item.from|Sort-Object path)
            $count+=$entries.Count;foreach($e in $entries){$total+=[long]$e.bytes}
            if($count -gt 100000 -or $total -gt 16GB){Fail 'Combined relocation budget exceeded.'}
            $manifest|Add-Member -NotePropertyName directoryKey -NotePropertyValue $destKey -Force
            $planned+= [PSCustomObject]@{from=$item.from;target=$item.target;entries=$entries;manifest=(Move-Json $manifest);index=$i}
        }
    return $planned
}
function Move-Managed([string]$root,[string]$backup,$old){
    if(!$old -or !$old.version){Fail 'No installed portable version to relocate.'}
    $moveClock=[Diagnostics.Stopwatch]::StartNew()
    $dest=[IO.Path]::GetFullPath([string]$inputData.destination).TrimEnd('\')
    $destParent=[IO.Path]::GetDirectoryName($dest)
    foreach($part in $dest.Substring(3).Split('\')){Check-Name $part;if($part -like '.updainium-*'){Fail 'Reserved relocation destination.'}}
    if($dest -ieq $root -or $dest.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase) -or $root.StartsWith($dest+'\',[StringComparison]::OrdinalIgnoreCase)){Fail 'Relocation paths overlap.'}
    Check-Ancestors $destParent
    if(!(Check-Item $destParent)){Fail 'Destination parent must exist.'}
    $destKey=Move-TextHash $dest.ToUpperInvariant()
    $destMutex=[Threading.Mutex]::new($false,"Local\UpdainiumPortable-$destKey")
    $destLocked=$false
    try{
        try{$destLocked=$destMutex.WaitOne(0)}catch [Threading.AbandonedMutexException]{$destLocked=$true}
        if(!$destLocked){Fail 'Destination is busy.'}
        Assert-Stopped $root
        $planned=@(Move-Plan $root $backup $dest $destKey)
        $total=0L;foreach($item in $planned){foreach($e in $item.entries){$total+=[long]$e.bytes}}
        $stage=Join-Path $destParent ('.updainium-move-'+$destKey)
        $revision=Move-TextHash (Move-Json $planned)
        $journal=Join-Path $stage 'plan.json'
        if(!(Check-Item $stage)){
            foreach($item in $planned){if(Check-Item $item.target){Fail 'Destination or recovery path already exists.'}}
            $drive=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($dest))
            if($drive.DriveType -ne 'Fixed' -or $drive.AvailableFreeSpace -lt ($total+16MB)){Fail 'Insufficient free space on fixed drive.'}
            [IO.Directory]::CreateDirectory($stage)|Out-Null
            $record=Move-Json @{schema=1;source=$root;destination=$dest;id=$inputData.sourceId;url=$inputData.sourceUrl;revision=$revision}
            $stream=[IO.File]::Open($journal,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
            try{$data=[Text.UTF8Encoding]::new($false).GetBytes($record);$stream.Write($data,0,$data.Length);$stream.Flush($true)}finally{$stream.Dispose()}
        }else{
            Check-Ancestors $stage;$file=Check-Item $journal
            if(!$file -or $file.PSIsContainer -or $file.Length -gt 16384){Fail 'Incomplete relocation journal; original is retained.'}
            $record=(Read-BoundedText $journal 16384)|ConvertFrom-Json
            if($record.schema -ne 1 -or $record.source -cne $root -or $record.destination -cne $dest -or $record.id -cne $inputData.sourceId -or $record.url -cne $inputData.sourceUrl -or $record.revision -cne $revision){Fail 'Relocation plan changed; original and staged files are retained.'}
        }
        foreach($item in $planned){
            $part=Join-Path $stage ('tree-'+$item.index)
            if(Check-Item $item.target){
                if(Check-Item $part){Fail 'Ambiguous staged and promoted trees.'}
                Move-Verify $item.target $item
                Move-CompareSecurity $item.from $item.target $item.entries
            }else{
                Move-Stage $part $item
                Move-CompareSecurity $item.from $part $item.entries
            }
        }
        Assert-Stopped $root
        foreach($item in $planned){
            $again=@(Move-Inventory $item.from|Sort-Object path)
            if((Move-Json $again) -cne (Move-Json $item.entries)){Fail 'Original files changed; catalog switch refused.'}
        }
        foreach($item in $planned){
            $part=Join-Path $stage ('tree-'+$item.index)
            if(Check-Item $part){[IO.Directory]::Move($part,$item.target)}
            Move-Verify $item.target $item
            Move-CompareSecurity $item.from $item.target $item.entries
        }
        Assert-Stopped $root
        foreach($item in $planned){
            if((Move-Json @(Move-Inventory $item.from|Sort-Object path)) -cne (Move-Json $item.entries)){Fail 'Original changed after copy; catalog switch refused.'}
        }
        return @{version=[string]$old.version;executable=(Join-Path $dest (Relative-Path $old.executable));rollback=[bool]($planned.Count -gt 1)}
    }finally{if($destLocked){$destMutex.ReleaseMutex()};$destMutex.Dispose()}
}
function Initialize-ReclaimMetadata {
    if ('UpdainiumNativeMetadata' -as [type]) { return }
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class UpdainiumNativeMetadata {
    [StructLayout(LayoutKind.Sequential)]
    struct Info {
        public uint Attributes;
        public System.Runtime.InteropServices.ComTypes.FILETIME Creation, Access, Write;
        public uint Volume, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
    }
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct StreamInfo {
        public long Size;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=296)] public string Name;
    }
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, ExactSpelling=true, SetLastError=true)]
    static extern SafeFileHandle CreateFileW(string path, uint access, uint share, IntPtr security, uint creation, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool GetFileInformationByHandle(SafeFileHandle file, out Info info);
    [StructLayout(LayoutKind.Sequential)]
    struct IoStatus { public IntPtr Status; public UIntPtr Information; }
    [DllImport("ntdll.dll")]
    static extern int NtQueryInformationFile(SafeFileHandle file, out IoStatus status, out uint eaSize, uint length, int informationClass);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, ExactSpelling=true, SetLastError=true)]
    static extern IntPtr FindFirstStreamW(string path, int level, out StreamInfo data, uint flags);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, ExactSpelling=true, SetLastError=true)]
    static extern bool FindNextStreamW(IntPtr handle, out StreamInfo data);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool FindClose(IntPtr handle);
    public static uint Verify(string path, bool directory) {
        using (var file=CreateFileW(path,0x88,7,IntPtr.Zero,3,0x02200000,IntPtr.Zero)) {
            Info i;
            if(file.IsInvalid || !GetFileInformationByHandle(file,out i))
                throw new System.IO.IOException("Native file identity unavailable.");
            if((i.Attributes & ~0xB0u)!=0 || ((i.Attributes & 0x10u)!=0)!=directory || (!directory && i.Links!=1))
                throw new System.IO.IOException("Special attributes, links or reparse points are protected.");
            IoStatus status; uint eaSize;
            if(NtQueryInformationFile(file,out status,out eaSize,4,7)!=0 || eaSize!=0)
                throw new System.IO.IOException("Extended attributes are protected or cannot be verified.");
            StreamInfo data;
            IntPtr h=FindFirstStreamW(path,0,out data,0);
            if(h==new IntPtr(-1)) {
                if(directory && Marshal.GetLastWin32Error()==38) return i.Attributes;
                throw new System.IO.IOException("Native stream inventory unavailable.");
            }
            try {
                int count=0;
                do {
                    if(++count>1 || data.Name!="::$DATA")
                        throw new System.IO.IOException("Alternate data streams are protected.");
                } while(FindNextStreamW(h,out data));
                if(Marshal.GetLastWin32Error()!=38 || (!directory && count!=1))
                    throw new System.IO.IOException("Native stream inventory incomplete.");
                return i.Attributes;
            } finally { FindClose(h); }
        }
    }
}
'@ -Language CSharp
}
function Reclaim-Metadata([string]$path,[bool]$directory) {
    $attrs=[UpdainiumNativeMetadata]::Verify($path,$directory)
    $acl=Get-Acl -LiteralPath $path
    $owner=$acl.GetOwner([Security.Principal.SecurityIdentifier])
    $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User
    if(!$owner -or $owner.Value -cne $sid.Value -or $acl.AreAccessRulesProtected -or @($acl.Access|Where-Object {!$_.IsInherited}).Count){Fail 'Explicit, shared or protected ownership metadata requires manual recovery.'}
    return ([string]$attrs+'|'+$acl.Sddl)
}
function Reclaim-CompareMetadata([string]$source,[string]$target,[bool]$directory) {
    if((Reclaim-Metadata $source $directory) -cne (Reclaim-Metadata $target $directory)){Fail 'Source and destination metadata differ; original remains protected.'}
}
function Reclaim-Write([string]$path,[string]$data) {
    $stream=[IO.File]::Open($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try{$bytes=[Text.UTF8Encoding]::new($false).GetBytes($data);$stream.Write($bytes,0,$bytes.Length);$stream.Flush($true)}finally{$stream.Dispose()}
}
function Reclaim-Read([string]$path,[long]$limit) {
    $item=Check-Item $path
    if(!$item -or $item.PSIsContainer -or $item.Length -gt $limit){Fail 'Invalid recovery journal or catalog.'}
    return Read-BoundedText $path ([int]$limit)
}
function Reclaim-ReadPlan([string]$path) {
    $item=Check-Item $path
    if(!$item -or $item.PSIsContainer -or $item.Length -gt 32MB){Fail 'Invalid recovery journal or catalog.'}
    # Unlike settings.json, this journal is written as strict UTF-8 without
    # a BOM. Preserve its exact text and reject invalid encoding.
    $stream=[IO.File]::Open($path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    try{
        if($stream.Length -gt 32MB){Fail 'Invalid recovery journal or catalog.'}
        $reader=[IO.StreamReader]::new($stream,[Text.UTF8Encoding]::new($false,$true),$false)
        try{return $reader.ReadToEnd()}finally{$reader.Dispose()}
    }finally{$stream.Dispose()}
}
function Reclaim-Manifest([string]$target,[string]$destKey) {
    return Read-Manifest $target $destKey
}
function Reclaim-ValidatePlan($planned,[string]$root,[string]$backup,[string]$dest,[string]$destKey) {
    if($planned.Count -lt 1 -or $planned.Count -gt 32){Fail 'Invalid relocation recovery tree count.'}
    $seen=@{};$targets=@{};$count=0;$bytes=0L
    $destParent=[IO.Path]::GetDirectoryName($dest)
    for($i=0;$i -lt $planned.Count;$i++){
        $item=$planned[$i]
        if($item.index -ne $i -or $seen.ContainsKey([string]$item.from) -or $targets.ContainsKey([string]$item.target)){Fail 'Ambiguous recovery tree identity.'}
        $seen[[string]$item.from]=$true;$targets[[string]$item.target]=$true
        if($i -eq 0){
            if($item.from -cne $root -or $item.target -cne $dest){Fail 'Original or destination identity changed.'}
        }elseif($item.from -ceq $backup){
            if($item.target -cne (Join-Path $destParent ('.updainium-previous-'+$destKey))){Fail 'Backup identity changed.'}
        }else{
            $name=[IO.Path]::GetFileName([string]$item.from)
            $pattern='^\.updainium-(snapshot|preserved)-'+[regex]::Escape($key)+'-([0-9]{19}-[a-f0-9]{32})$'
            if($name -cmatch $pattern){
                $targetName='.updainium-'+$Matches[1]+'-'+$destKey+'-'+$Matches[2]
            }else{Fail 'Unrecognized original recovery path.'}
            if($item.from -cne (Join-Path $parent $name) -or $item.target -cne (Join-Path $destParent $targetName)){Fail 'Unrecognized recovery path.'}
        }
        Check-Ancestors $item.target
        $m=Reclaim-Manifest $item.target $destKey
        if(!$m -or ($i -eq 0 -and !$m.version) -or $m.directoryKey -cne $destKey -or !$m.sourceUrl){Fail 'Destination manifest no longer matches the relocation.'}
        $owned=@{};$dirs=@{}
        foreach($file in $m.files){
            $rel=Relative-Path ([string]$file.path)
            $owned[$rel]=[string]$file.sha256
            $d=[IO.Path]::GetDirectoryName($rel)
            while($d){$dirs[$d]=$true;$d=[IO.Path]::GetDirectoryName($d)}
        }
        $entries=@{};$fileCount=0;$markerSeen=$false
        foreach($entry in $item.entries){
            $count++
            if($count -gt 100000 -or $moveClock.Elapsed.TotalSeconds -gt 180){Fail 'Recovery plan exceeds its budget.'}
            $rel=[string]$entry.path
            if($rel.Length -gt 4096 -or $rel.Split('\').Count -gt 32 -or $entries.ContainsKey($rel)){Fail 'Invalid or duplicate recovery path.'}
            foreach($part in $rel.Split('\')){Check-Name $part}
            $entries[$rel]=$entry
            if($entry.kind -eq 'directory'){
                if(!$dirs.ContainsKey($rel) -or $entry.bytes -ne 0 -or $entry.hash){Fail 'Unowned or empty directories remain protected.'}
            }elseif($entry.kind -eq 'file'){
                if($entry.bytes -lt 0 -or $entry.hash -notmatch '^[A-Fa-f0-9]{64}$'){Fail 'Invalid file evidence.'}
                $bytes += [long]$entry.bytes
                if($bytes -gt 16GB){Fail 'Recovery plan exceeds its byte budget.'}
                if($rel -ieq $marker){$markerSeen=$true}
                else{
                    if(!$owned.ContainsKey($rel) -or $entry.hash -ine $owned[$rel]){Fail 'User data or modified package files remain protected.'}
                    $fileCount++
                }
            }else{Fail 'Unknown recovery path type.'}
        }
        if(!$markerSeen -or $fileCount -ne $owned.Count){Fail 'Incomplete package ownership evidence.'}
        Move-Verify $item.target $item
        # Destination manifests are bound to the destination key, not the original path.
        Assert-Stopped $item.target $destKey
    }
}
function Reclaim-Subset([string]$folder,$item,[bool]$partial) {
    Check-Ancestors $folder
    Reclaim-CompareMetadata $folder $item.target $true
    $expected=@{};foreach($e in $item.entries){$expected[$e.path]=$e}
    $actual=@(Move-Inventory $folder)
    if(!$partial -and $actual.Count -ne $expected.Count){Fail 'Original recovery tree changed.'}
    if($partial -and $actual.Count -gt 0 -and !(@($actual|Where-Object {$_.path -ieq $marker}).Count)){Fail 'Original ownership marker disappeared before cleanup finished.'}
    foreach($e in $actual){
        if(!$expected.ContainsKey($e.path)){Fail 'Additional data remains protected.'}
        $old=$expected[$e.path]
        if($e.kind -cne $old.kind -or $e.bytes -ne $old.bytes -or $e.hash -cne $old.hash){Fail 'Original recovery data changed.'}
        Reclaim-CompareMetadata (Join-Path $folder $e.path) (Join-Path $item.target $e.path) ($e.kind -eq 'directory')
    }
    return $actual
}
function Reclaim-CheckCatalog([string]$root,[string]$dest){
    $path=[string]$inputData.catalogPath
    if(!$path -or [IO.Path]::GetFileName($path) -cne 'settings.json'){Fail 'Missing trusted catalog path.'}
    Check-Ancestors ([IO.Path]::GetDirectoryName($path))
    $catalog=(Reclaim-Read $path 64MB)|ConvertFrom-Json
    $rows=@($catalog.sources)
    $found=@($rows|Where-Object {$_.id -ceq $inputData.sourceId})
    if($catalog.version -ne 1 -or $rows.Count -gt 1000 -or $found.Count -ne 1 -or $found[0].url -cne $inputData.sourceUrl -or !$found[0].portableDirectory -or ([string]$found[0].portableDirectory).Replace('/','\').TrimEnd('\') -ine $dest -or ($null -ne $found[0].trackingOnly -and ($found[0].trackingOnly -isnot [bool] -or $found[0].trackingOnly)) -or $null -ne $found[0].packageIdentity -or $null -ne $found[0].appIdentifier){Fail 'Current catalog binding changed.'}
    if($inputData.operation -ceq 'reclaim-commit' -and $null -ne $found[0].updateAuthority -and ($found[0].updateAuthority -isnot [string] -or $found[0].updateAuthority -cne 'updainium')){Fail 'Managed cleanup authority changed.'}
    foreach($row in $rows){
        if($row.id -ceq $inputData.sourceId -or !$row.portableDirectory){continue}
        $other=([string]$row.portableDirectory).Replace('/','\').TrimEnd('\')
        foreach($path in @($root,$dest)){
            if($other -ieq $path -or $other.StartsWith($path+'\',[StringComparison]::OrdinalIgnoreCase) -or $path.StartsWith($other+'\',[StringComparison]::OrdinalIgnoreCase)){Fail 'Another tracked installation overlaps recovery paths.'}
        }
    }
}
function Reclaim-Managed([string]$root,[string]$backup){
    $moveClock=[Diagnostics.Stopwatch]::StartNew()
    $dest=[IO.Path]::GetFullPath([string]$inputData.destination).TrimEnd('\')
    $destParent=[IO.Path]::GetDirectoryName($dest)
    $destKey=Move-TextHash $dest.ToUpperInvariant()
    if($dest -ieq $root -or $dest.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase) -or $root.StartsWith($dest+'\',[StringComparison]::OrdinalIgnoreCase)){Fail 'Recovery paths overlap.'}
    if([IO.DriveInfo]::new([IO.Path]::GetPathRoot($root)).DriveType -ne 'Fixed' -or [IO.DriveInfo]::new([IO.Path]::GetPathRoot($dest)).DriveType -ne 'Fixed'){Fail 'Fixed local drives required.'}
    foreach($part in $dest.Substring(3).Split('\')){Check-Name $part;if($part -like '.updainium-*'){Fail 'Reserved recovery destination.'}}
    Check-Ancestors $dest
    $destMutex=[Threading.Mutex]::new($false,"Local\UpdainiumPortable-$destKey")
    $destLocked=$false
    try{
        try{$destLocked=$destMutex.WaitOne(0)}catch [Threading.AbandonedMutexException]{$destLocked=$true}
        if(!$destLocked){Fail 'Destination is busy.'}
        if((Check-Item $txn) -or ($legacyBackup -and (Check-Item $legacyBackup)) -or (Check-Item (Join-Path $destParent ('.updainium-txn-'+$destKey)))){Fail 'Pending or legacy portable transaction requires recovery.'}
        Reclaim-CheckCatalog $root $dest
        $stage=Join-Path $destParent ('.updainium-move-'+$destKey)
        Check-Ancestors $stage
        $record=(Reclaim-Read (Join-Path $stage 'plan.json') 16384)|ConvertFrom-Json
        if($record.schema -ne 1 -or $record.source -cne $root -or $record.destination -cne $dest -or $record.id -cne $inputData.sourceId -or $record.url -cne $inputData.sourceUrl -or $record.revision -notmatch '^[A-F0-9]{64}$'){Fail 'No exact relocation journal exists.'}
        $pending=Join-Path $stage 'reclaim.pending'
        $done=Join-Path $stage 'reclaim.done'
        if(Check-Item $done){Fail 'Original relocation copy already reclaimed.'}
        $recovering=[bool](Check-Item $pending)
        if($recovering){
            # The receipt binds the exact persisted JSON, not a reserialization.
            # Windows PowerShell can wrap a JSON array in another array when its
            # output is captured directly in @(...), including a one-tree plan.
            $raw=Reclaim-ReadPlan $pending
        }else{
            if(!(Check-Item $root)){Fail 'Original relocation copy is missing.'}
            $planned=@(Move-Plan $root $backup $dest $destKey)
            $raw=Move-Json $planned
        }
        if((Move-TextHash $raw) -cne $record.revision -or [Text.Encoding]::UTF8.GetByteCount($raw) -gt 32MB){Fail 'Original relocation plan changed.'}
        if($recovering){
            if(!$raw.TrimStart().StartsWith('[')){Fail 'Invalid recovery journal array.'}
            $decoded=ConvertFrom-Json -InputObject $raw
            $planned=@($decoded)
            if($planned.Count -lt 1 -or $planned.Count -gt 32 -or @($planned|Where-Object {$_ -isnot [PSCustomObject]}).Count){Fail 'Invalid recovery journal trees.'}
        }
        Initialize-ReclaimMetadata
        Reclaim-ValidatePlan $planned $root $backup $dest $destKey
        $bytes=0L;$files=0
        foreach($item in $planned){
            $quarantine=Join-Path $parent ('.updainium-reclaim-'+$key+'-'+$destKey+'-'+$item.index)
            $exists=[bool](Check-Item $item.from);$held=[bool](Check-Item $quarantine)
            $moved=Join-Path $stage ('reclaim.moved-'+$item.index)
            $renamed=[bool](Check-Item $moved)
            if($renamed -and (!$recovering -or (Reclaim-Read $moved 128) -cne $record.revision)){Fail 'Invalid recovery move receipt.'}
            if(($exists -and ($held -or $renamed)) -or ($held -and !$recovering) -or (!$exists -and !$held -and !$renamed)){Fail 'Original recovery tree reappeared or is ambiguous.'}
            if($exists -or $held){
                $folder=if($exists){$item.from}else{$quarantine}
                Assert-Stopped $folder
                foreach($e in @(Reclaim-Subset $folder $item $held)){if($e.kind -eq 'file'){$bytes += [long]$e.bytes;$files++}}
            }
        }
        $preview=@{originalPath=$root;bytes=$bytes;files=$files;revision=[string]$record.revision;recovering=$recovering}
        if($inputData.operation -eq 'reclaim-preview'){return $preview}
        if($inputData.revision -cne $record.revision){Fail 'Recovery review changed; inspect again.'}
        Reclaim-CheckCatalog $root $dest
        if(!$recovering){Reclaim-Write $pending $raw}
        foreach($item in $planned){
            $quarantine=Join-Path $parent ('.updainium-reclaim-'+$key+'-'+$destKey+'-'+$item.index)
            Reclaim-CheckCatalog $root $dest
            Move-Verify $item.target $item;Assert-Stopped $item.target $destKey
            $moved=Join-Path $stage ('reclaim.moved-'+$item.index)
            $renamed=[bool](Check-Item $moved)
            if($renamed -and (Reclaim-Read $moved 128) -cne $record.revision){Fail 'Invalid recovery move receipt.'}
            if(Check-Item $item.from){
                if($renamed -or (Check-Item $quarantine)){Fail 'Original recovery tree reappeared or quarantine already exists.'}
                $null=@(Reclaim-Subset $item.from $item $false);Assert-Stopped $item.from
                [IO.Directory]::Move($item.from,$quarantine)
            }
            if(!(Check-Item $quarantine)){if(!$renamed){Fail 'Original recovery tree disappeared.'};continue}
            if(!$renamed){Reclaim-Write $moved ([string]$record.revision)}
            Assert-Stopped $quarantine
            $entries=@(Reclaim-Subset $quarantine $item $true)
            # Exact files first; only empty directories; ownership marker last.
            foreach($e in @($entries|Where-Object {$_.kind -eq 'file' -and $_.path -ine $marker})){
                if($moveClock.Elapsed.TotalSeconds -gt 180){Fail 'Recovery cleanup time limit exceeded.'}
                $path=Join-Path $quarantine $e.path
                Check-Ancestors ([IO.Path]::GetDirectoryName($path))
                Reclaim-CompareMetadata $path (Join-Path $item.target $e.path) $false
                if((Move-Hash $path) -cne $e.hash){Fail 'Reviewed recovery file changed.'}
                [IO.File]::Delete($path)
            }
            foreach($e in @($entries|Where-Object {$_.kind -eq 'directory'}|Sort-Object {$_.path.Length} -Descending)){
                $path=Join-Path $quarantine $e.path
                Check-Ancestors $path
                Reclaim-CompareMetadata $path (Join-Path $item.target $e.path) $true
                [IO.Directory]::Delete($path,$false)
            }
            $markerPath=Join-Path $quarantine $marker
            if(Check-Item $markerPath){
                $expected=@($item.entries|Where-Object {$_.path -ieq $marker})[0]
                Reclaim-CompareMetadata $markerPath (Join-Path $item.target $marker) $false
                if((Move-Hash $markerPath) -cne $expected.hash){Fail 'Original ownership marker changed.'}
                if(@([IO.Directory]::EnumerateFileSystemEntries($quarantine)|Select-Object -First 2).Count -ne 1){Fail 'Additional recovery data remains protected.'}
                [IO.File]::Delete($markerPath)
            }
            Reclaim-CompareMetadata $quarantine $item.target $true
            [IO.Directory]::Delete($quarantine,$false)
        }
        Reclaim-Write $done ([string]$record.revision)
        return $preview
    }finally{if($destLocked){$destMutex.ReleaseMutex()};$destMutex.Dispose()}
}
function Review-StartupPackage([string]$root,$manifest,[bool]$preview=$false) {
    if (!$manifest -or !$manifest.version -or !$manifest.executable -or !$manifest.sourceUrl -or !$manifest.directoryKey) { Fail 'Login launch requires a complete source-bound managed package.' }
    $moveClock=[Diagnostics.Stopwatch]::StartNew()
    $owned=@{}
    foreach($f in $manifest.files){$owned[(Relative-Path ([string]$f.path))]=[string]$f.sha256}
    $seen=0;$total=0L;$data=@()
    foreach($item in @(Move-Inventory $root)){
        if($item.kind -ne 'file' -or $item.path -ieq $marker){continue}
        if($owned.ContainsKey($item.path)){
            if($item.hash -ine $owned[$item.path]){Fail "Managed package file changed: $($item.path)"}
            $seen++;continue
        }
        # Extra bytes are not package authority. Accept only individually
        # reviewed bounded UTF-8 data, never unknown binary or script files.
        $ext=[IO.Path]::GetExtension([string]$item.path).ToLowerInvariant()
        if($ext -notin @('.json','.ini','.cfg','.conf','.txt','.log','.yaml','.yml','.xml','.toml','.csv')){Fail "Unknown non-data file prevents login launch: $($item.path)"}
        $total += [long]$item.bytes
        if($data.Count -ge 32 -or $item.bytes -gt 16384 -or $total -gt 65536){Fail 'Extra login data exceeds the review budget.'}
        $path=Join-Path $root (Relative-Path ([string]$item.path))
        $text=[string](Read-BoundedText $path 16384)
        if($text -match '[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]'){Fail "Non-text or ambiguous login data: $($item.path)"}
        if((Move-Hash $path) -cne $item.hash){Fail "Login data changed during review: $($item.path)"}
        $data+= [pscustomobject][ordered]@{path=[string]$item.path;bytes=[long]$item.bytes;sha256=([string]$item.hash).ToLowerInvariant();text=$(if($preview){$text}else{''})}
    }
    if($seen -ne $owned.Count){Fail 'Managed package files are missing.'}
    $data=@($data|Sort-Object -Property path -CaseSensitive)
    $identity=@($data|ForEach-Object{[pscustomobject][ordered]@{path=$_.path;bytes=$_.bytes;sha256=$_.sha256}})
    $revision=if($data.Count){(Move-TextHash (ConvertTo-Json -InputObject $identity -Depth 4 -Compress)).ToLowerInvariant()}else{$null}
    return [pscustomobject]@{revision=$revision;files=$data}
}
function Verify-StartupPackage([string]$root,$manifest) {
    $review=Review-StartupPackage $root $manifest
    $expected=$inputData.startupDataRevision
    if($null -eq $review.revision){return ($null -eq $expected)}
    return ($expected -is [string] -and $expected -cmatch '^[a-f0-9]{64}$' -and $review.revision -ceq $expected)
}
function Prepare-Launch([string]$root, [string]$backup) {
    $state = State $root $backup
    if (!$state.executable) { Fail 'Portable executable is missing. Reinstall the package to repair it.' }
    if ($inputData.startupVerified -eq $true) {
        $manifest = Read-Manifest $root
        if (!(Verify-StartupPackage $root $manifest)) { Fail 'Login launch requires a complete source-bound, unchanged managed package.' }
    }
    $running = @(Running-Processes $root)
    $state.running = $running.Count -gt 0
    $state.processIds = @($running | Where-Object { $_.path -ieq $state.executable } | ForEach-Object { $_.id })
    return $state
}
try {
    if ($inputData.sourceId -cnotmatch '\A[A-Za-z0-9][A-Za-z0-9._-]{0,127}\z' -or $inputData.sourceId -cin @('constructor','prototype','toString','toLocaleString','valueOf','hasOwnProperty','isPrototypeOf','propertyIsEnumerable')) { Fail 'Invalid portable source ID.' }
    $raw = ([string]$inputData.directory).Replace('/', '\').Trim()
    if ($raw -notmatch '^[A-Za-z]:\\[^\\]') { Fail 'Choose an absolute local drive folder, not a drive root or network path.' }
    $raw = $raw.TrimEnd('\')
    foreach ($part in $raw.Substring(3).Split('\')) {
        Check-Name $part
        if ($part -like '.updainium-*') { Fail 'Reserved Updainium work directory.' }
    }
    $root = [IO.Path]::GetFullPath($raw)
    $parent = [IO.Path]::GetDirectoryName($root)
    Check-Ancestors $root
    $ancestor = $parent
    while ($ancestor) {
        if (Test-Path -LiteralPath (Join-Path $ancestor $marker)) { Fail 'Choose a folder outside other managed applications.' }
        $ancestor = [IO.Path]::GetDirectoryName($ancestor)
    }
    if (!$inputData.sourceUrl -or $inputData.sourceUrl -notmatch '^https://[^/\s]+/.+') { Fail 'Invalid portable source URL.' }
    $algorithm = [Security.Cryptography.SHA256]::Create()
    try { $key = [BitConverter]::ToString($algorithm.ComputeHash([Text.Encoding]::UTF8.GetBytes($root.ToUpperInvariant()))).Replace('-', '') } finally { $algorithm.Dispose() }
    $backup = Join-Path $parent ('.updainium-previous-' + $key)
    $legacyBackup = if ($inputData.sourceId -cmatch '\A[A-Za-z0-9_-]{1,80}\z') { Join-Path $parent ('.updainium-previous-' + $inputData.sourceId) } else { $null }
    $txn = Join-Path $parent ('.updainium-txn-' + $key)
    $mutex = [Threading.Mutex]::new($false, "Local\UpdainiumPortable-$key")
    $locked = $false
    try {
        try { $locked = $mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $locked = $true }
        if (!$locked) { Fail 'Another portable operation is in progress.' }
        if ($inputData.operation -in @('reclaim-preview','reclaim-commit')) {
            Reclaim-Managed $root $backup | ConvertTo-Json -Depth 5 -Compress
            exit 0
        }
        if ($inputData.operation -eq 'open-folder') {
            if (Check-Item $txn) { Fail 'A portable transaction requires recovery before opening the folder.' }
            $owned = Read-Manifest $root
            if (!$owned -or !$owned.version) { Fail 'No managed portable version is installed.' }
            @{ version = [string]$owned.version; executable = $null; rollback = $false } | ConvertTo-Json -Compress
            exit 0
        }
        if ($legacyBackup -and (Check-Item $legacyBackup)) {
            if (Check-Item $backup) { Fail 'Two portable backup locations exist; resolve them before continuing.' }
            $legacy = Read-Manifest $legacyBackup
            if (!$legacy) { Fail 'Unrecognized legacy backup folder.' }
            [IO.Directory]::Move($legacyBackup, $backup)
        }
        Recover-Transaction $txn $root $backup
        $old = Read-Manifest $root
        $previous = Read-Manifest $backup
        if ($inputData.operation -eq 'status') {
            $state = State $root $backup
            if ($inputData.checkRunning -eq $true -and $state.executable) { $state.running = @(Running-Processes $root).Count -gt 0 }
            $state | ConvertTo-Json -Depth 5 -Compress; exit 0
        }
        if ($inputData.operation -eq 'startup-review') {
            Review-StartupPackage $root $old $true | ConvertTo-Json -Depth 5 -Compress; exit 0
        }
        if ($inputData.operation -eq 'launch') { Prepare-Launch $root $backup | ConvertTo-Json -Depth 5 -Compress; exit 0 }
        if ($inputData.operation -eq 'relocate') { Move-Managed $root $backup $old | ConvertTo-Json -Depth 5 -Compress; exit 0 }
        if ($inputData.operation -notin @('install', 'rollback', 'uninstall')) { Fail 'Unsupported portable operation.' }
        Assert-Stopped $root
        if ($inputData.automaticFrom -and (!$old -or $old.version -cne $inputData.automaticFrom -or !(Test-PackageIntact $root $old))) { Fail "Automatic update requires an unchanged intact managed installation." }
        if ($inputData.repair -and ($inputData.operation -ne 'install' -or !$old -or !$old.version -or $old.version -cne $inputData.version)) { Fail 'Repair requires the exact installed version.' }
        if ($old) { $null = @(Safe-Entries $root) }
        if ($previous) { $null = @(Safe-Entries $backup) }
        $retention = 1
        if ($null -ne $inputData.retention) {
            if ([string]$inputData.retention -notmatch '^[1-5]$') { Fail 'Rollback retention must be between 1 and 5.' }
            $retention = [int]$inputData.retention
        }
        $budgetGiB = if ($null -eq $inputData.retentionBudgetGiB) { 16 } else { [int]$inputData.retentionBudgetGiB }
        if ($budgetGiB -lt 1 -or $budgetGiB -gt 128) { Fail 'Rollback storage budget must be between 1 and 128 GiB.' }
        $selectedSnapshot = $null
        $restorePath = $backup
        if ($inputData.operation -eq 'rollback') {
            $selectedSnapshot = if ($inputData.snapshotId) { [string]$inputData.snapshotId } else { 'previous' }
            if ($selectedSnapshot -ne 'previous') { $restorePath = Snapshot-Path $selectedSnapshot }
            $previous = Read-Manifest $restorePath
            if (!(Test-PackageIntact $restorePath $previous)) { Fail 'The selected rollback package is unavailable or modified.' }
        }
        if ($inputData.operation -eq 'uninstall' -and (!$old -or !$old.version)) { Fail 'No managed portable version is installed.' }
        if ((Test-Path -LiteralPath $backup) -and !$previous) { Fail 'Backup location is already occupied.' }
        [IO.Directory]::CreateDirectory($parent) | Out-Null
        [IO.Directory]::CreateDirectory($txn) | Out-Null
        $snapshotId = [DateTime]::UtcNow.Ticks.ToString('D19') + '-' + [Guid]::NewGuid().ToString('N')
        $journal = @{ schema = 1; sourceId = $inputData.sourceId; sourceUrl = $inputData.sourceUrl; directoryKey = $key; retention = $retention; retentionBudgetGiB = $budgetGiB; snapshotId = $snapshotId; selectedSnapshot = $selectedSnapshot; operation = [string]$inputData.operation; readySchema = 3 } | ConvertTo-Json -Compress
        $pending = Join-Path $txn 'transaction.pending'
        $stream = [IO.File]::Open($pending, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        try {
            $bytes = [Text.UTF8Encoding]::new($false).GetBytes($journal)
            $stream.Write($bytes, 0, $bytes.Length)
            $stream.Flush($true)
        } finally { $stream.Dispose() }
        [IO.File]::Move($pending, (Join-Path $txn 'transaction.json'))
        $stage = Join-Path $txn 'stage'
        $current = Join-Path $txn 'current'
        try {
            [IO.Directory]::CreateDirectory($stage) | Out-Null
            $manifest = @{ schema = 1; sourceId = $inputData.sourceId; sourceUrl = $inputData.sourceUrl; directoryKey = $key; version = $null; executable = $null; files = @(); packageFormat = $(if($old -and $old.packageFormat){[string]$old.packageFormat}else{'zip'}) }
            if ($inputData.operation -eq 'install') {
                if (!$inputData.version) { Fail 'A versioned portable release is required.' }
                $format = if ($inputData.standaloneExe -eq $true) { 'exe' } else { 'zip' }
                if ($old -and ($old.version -or $previous)) {
                    $oldFormat = if ($old.packageFormat) { [string]$old.packageFormat } elseif ($previous.packageFormat) { [string]$previous.packageFormat } else { 'zip' }
                    if ($oldFormat -ne $format) { Fail 'Cannot switch the format of an installed managed package.' }
                }
                $manifest.packageFormat = $format
                if ($format -eq 'exe') {
                    if ($inputData.archive -notmatch '\.exe$' -or $inputData.sha256 -notmatch '^[a-fA-F0-9]{64}$') { Fail 'A checksum-bound standalone EXE is required.' }
                    $name = Relative-Path ([string]$inputData.executable)
                    if ($name -match '[\\/]' -or $name -notmatch '\.exe$') { Fail 'A stable top-level executable filename is required.' }
                    if ($old -and $old.version -and $old.executable -cne $name) { Fail 'Cannot change a managed standalone executable filename.' }
                    $item = Check-Item $inputData.archive
                    if (!$item -or $item.PSIsContainer -or $item.Length -gt 16GB) { Fail 'Invalid standalone executable.' }
                    $target = Join-Path $stage $name
                    Copy-Safe $inputData.archive $target
                    if ((Hash $target) -ine [string]$inputData.sha256) { Fail 'Standalone EXE checksum mismatch.' }
                } else {
                    if ($inputData.archive -notmatch '\.zip$') { Fail 'A versioned ZIP release is required.' }
                    Extract-Zip $inputData.archive $stage ([string]$inputData.sha256)
                    $top = @(Get-ChildItem -LiteralPath $stage -Force)
                    if ($top.Count -eq 1 -and $top[0].PSIsContainer) {
                        $wrapped = $top[0].FullName
                        foreach ($child in @(Get-ChildItem -LiteralPath $wrapped -Force)) {
                            if (Test-Path -LiteralPath (Join-Path $stage $child.Name)) { Fail 'Conflicting nested ZIP root.' }
                            Move-Item -LiteralPath $child.FullName -Destination $stage
                        }
                        [IO.Directory]::Delete($wrapped)
                    }
                }
                $manifest.version = [string]$inputData.version
                $manifest.executable = Choose-Executable $stage ([string]$inputData.executable) $old
                $manifest.files = @(Safe-Tree $stage | ForEach-Object {
                    $relative = Relative-Path (Rel $stage $_.FullName)
                    @{ path = $relative; sha256 = (Hash $_.FullName) }
                })
            } elseif ($inputData.operation -eq 'rollback') {
                $manifest.packageFormat = if ($previous.packageFormat) { [string]$previous.packageFormat } else { 'zip' }
                $manifest.version = $previous.version
                $manifest.executable = $previous.executable
                $manifest.files = @($previous.files)
                foreach ($f in $previous.files) {
                    $relative = Relative-Path $f.path
                    $from = Join-Path $restorePath $relative
                    if (!(Test-Path -LiteralPath $from -PathType Leaf) -or (Hash $from) -ne $f.sha256) { Fail "Backup package file is missing or modified: $relative" }
                    Copy-Safe $from (Join-Path $stage $relative)
                }
            }
            if ($inputData.repair) {
                if ($manifest.executable -cne $old.executable -or @($manifest.files).Count -ne @($old.files).Count) { Fail 'The release does not match the installed package manifest.' }
                $original = @{}
                foreach ($file in $old.files) { $original[(Relative-Path ([string]$file.path))] = [string]$file.sha256 }
                foreach ($file in $manifest.files) {
                    if (!$original.ContainsKey($file.path) -or $original[$file.path] -ine $file.sha256) { Fail 'The release does not match the installed package manifest.' }
                }
            }
            $originalDigest=if(Check-Item $root){Staged-TreeDigest $root $true}else{$null}
            Initialize-ReclaimMetadata
            $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User
            $privateStage=!$old -or (Get-Acl -LiteralPath $root).GetOwner([Security.Principal.SecurityIdentifier]).Value -ceq $sid.Value
            if($privateStage){
                Set-StagedCurrentOwner $stage $true
                foreach($entry in @(Safe-Entries $stage)){Set-StagedCurrentOwner $entry.FullName ([bool]$entry.PSIsContainer)}
            }
            Preserve-Data $root $old $stage
            Write-Manifest $stage $manifest
            if($privateStage){Set-StagedCurrentOwner (Join-Path $stage $marker) $false}
            $stagedManifest = Read-Manifest $stage
            if (!(Test-StagedManifest $stage $stagedManifest ([string]$inputData.operation))) { Fail "Staged portable package does not match its manifest." }
            foreach($file in @(Safe-Tree $stage)){Flush-File $file.FullName}
            $readyDigest=Staged-TreeDigest $stage $true
            Assert-Stopped $root
            $currentDigest=if(Check-Item $root){Staged-TreeDigest $root $true}else{$null}
            if($originalDigest -cne $currentDigest){Fail 'Original portable tree changed during staging; no files were promoted.'}
            $readyStream = [IO.File]::Open((Join-Path $txn 'ready'), [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
            try { $readyBytes=[Text.Encoding]::UTF8.GetBytes((@{schema=3;digest=$readyDigest;originalDigest=$originalDigest}|ConvertTo-Json -Compress));$readyStream.Write($readyBytes,0,$readyBytes.Length);$readyStream.Flush($true) } finally { $readyStream.Dispose() }
            if (Check-Item $root) { [IO.Directory]::Move($root, $current) }
            [IO.Directory]::Move($stage, $root)
        } finally {
            Recover-Transaction $txn $root $backup
        }
        State $root $backup | ConvertTo-Json -Depth 5 -Compress
    } finally {
        if ($locked) { $mutex.ReleaseMutex() }
        $mutex.Dispose()
    }
} catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }
