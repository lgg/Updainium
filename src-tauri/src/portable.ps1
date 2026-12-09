$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$ProgressPreference = 'SilentlyContinue'
$inputData = ConvertFrom-Json $env:UPDAINIUM_PORTABLE_INPUT
$marker = '.updainium-portable.json'
function Fail([string]$message) { throw $message }
function Check-Name([string]$name) {
    if (!$name -or $name -match '[<>:"/\\|?*\x00-\x1f]' -or $name -match '[ .]$' -or
        $name -match '^(CON|PRN|AUX|NUL|COM[0-9¹²³]|LPT[0-9¹²³])(\.|$)' -or $name -in @('.', '..')) {
        Fail "Unsafe Windows path component: $name"
    }
}
function Relative-Path([string]$value) {
    $value = $value.Replace('/', '\')
    foreach ($part in $value.Split('\')) { Check-Name $part }
    if ($value.Split('\')[0] -ieq $marker) { Fail 'Reserved manifest filename.' }
    return $value
}
function Check-Item([string]$path) {
    if (Test-Path -LiteralPath $path) {
        $item = Get-Item -LiteralPath $path -Force
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { Fail "Reparse points are not supported: $path" }
        return $item
    }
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
function Safe-Entries([string]$root) {
    $item = Check-Item $root
    if (!$item -or !$item.PSIsContainer) { Fail "Missing directory: $root" }
    foreach ($child in Get-ChildItem -LiteralPath $root -Force) {
        if ($child.Attributes -band [IO.FileAttributes]::ReparsePoint) { Fail "Reparse point: $($child.FullName)" }
        $child
        if ($child.PSIsContainer) { Safe-Entries $child.FullName }
    }
}
function Safe-Tree([string]$root) { Safe-Entries $root | Where-Object { !$_.PSIsContainer } }
function Hash([string]$path) { (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash }
function Rel([string]$root, [string]$path) { $path.Substring($root.Length + 1) }
function Read-Manifest([string]$root) {
    if (!(Test-Path -LiteralPath $root)) { return $null }
    $item = Check-Item $root
    if (!$item.PSIsContainer) { Fail 'The installation path is not a folder.' }
    $file = Join-Path $root $marker
    if (!(Test-Path -LiteralPath $file)) {
        if (@(Get-ChildItem -LiteralPath $root -Force).Count) { Fail "Folder is not empty and is not owned by Updainium: $root" }
        return $null
    }
    $manifestItem = Check-Item $file
    if ($manifestItem.PSIsContainer) { Fail 'Invalid portable manifest.' }
    $m = Get-Content -LiteralPath $file -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($m.schema -ne 1 -or $m.sourceId -cne $inputData.sourceId) { Fail 'The folder belongs to a different portable application.' }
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
    [IO.File]::WriteAllText((Join-Path $root $marker), $json, [Text.UTF8Encoding]::new($false))
}
function Copy-Safe([string]$from, [string]$to) {
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to)) | Out-Null
    [IO.File]::Copy($from, $to, $false)
}
function Preserve-Data([string]$old, $manifest, [string]$stage) {
    if (!$manifest) { return }
    $owned = @{}
    foreach ($f in $manifest.files) { $owned[[string]$f.path] = [string]$f.sha256 }
    foreach ($f in @(Safe-Entries $old)) {
        $relative = Rel $old $f.FullName
        if ($relative -ieq $marker) { continue }
        $null = Relative-Path $relative
        $target = Join-Path $stage $relative
        if ($f.PSIsContainer) {
            if (Test-Path -LiteralPath $target -PathType Leaf) { Fail "Package conflicts with an existing folder: $relative" }
            [IO.Directory]::CreateDirectory($target) | Out-Null
            continue
        }
        $hash = Hash $f.FullName
        if ($owned.ContainsKey($relative) -and $owned[$relative] -eq $hash) { continue }
        if (Test-Path -LiteralPath $target) {
            if (!(Test-Path -LiteralPath $target -PathType Leaf) -or (Hash $target) -ne $hash) {
                Fail "Update would overwrite a user-created or modified file: $relative. Move it aside or back it up first."
            }
        } else { Copy-Safe $f.FullName $target }
    }
}
function Extract-Zip([string]$archive, [string]$stage) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        if ($zip.Entries.Count -gt 100000) { Fail 'ZIP has too many entries.' }
        $total = [long]0
        $names = @{}
        foreach ($entry in $zip.Entries) {
            $name = $entry.FullName.Replace('/', '\')
            $isDir = $name.EndsWith('\')
            $relative = Relative-Path $name.TrimEnd('\')
            $kind = ($entry.ExternalAttributes -shr 16) -band 0xf000
            if ($kind -notin @(0, 0x4000, 0x8000) -or ($entry.ExternalAttributes -band 0x400)) { Fail "Unsupported ZIP link or special file: $relative" }
            if ($names.ContainsKey($relative)) { Fail "Duplicate ZIP path: $relative" }
            $names[$relative] = $true
            $target = Join-Path $stage $relative
            if ($isDir) { [IO.Directory]::CreateDirectory($target) | Out-Null; continue }
            if ($entry.Length -lt 0 -or $entry.Length -gt (8GB - $total)) { Fail 'ZIP exceeds the 8 GiB extraction limit.' }
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target)) | Out-Null
            $src = $entry.Open()
            try {
                $dst = [IO.File]::Open($target, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
                try {
                    $buffer = New-Object byte[] 65536
                    $written = [long]0
                    while (($n = $src.Read($buffer, 0, $buffer.Length)) -gt 0) {
                        $written += $n
                        if ($written -gt $entry.Length -or $n -gt (8GB - $total)) { Fail 'ZIP exceeded its declared size or extraction limit.' }
                        $total += $n
                        $dst.Write($buffer, 0, $n)
                    }
                    if ($written -ne $entry.Length) { Fail 'Incomplete ZIP entry.' }
                } finally { $dst.Dispose() }
            } finally { $src.Dispose() }
        }
    } finally { $zip.Dispose() }
}
function Choose-Executable([string]$root, [string]$requested, $old) {
    if (!$requested -and $old -and $old.executable -and (Test-Path -LiteralPath (Join-Path $root $old.executable) -PathType Leaf)) { $requested = $old.executable }
    if ($requested) {
        $relative = Relative-Path $requested
        if ($relative -notmatch '\.exe$' -or !(Test-Path -LiteralPath (Join-Path $root $relative) -PathType Leaf)) { Fail "Executable not found in package: $relative" }
        return $relative
    }
    $all = @(Safe-Tree $root | Where-Object { $_.Extension -ieq '.exe' })
    $top = @($all | Where-Object { $_.DirectoryName -ieq $root })
    if ($top.Count -eq 1) { return (Rel $root $top[0].FullName) }
    if ($all.Count -eq 1) { return (Rel $root $all[0].FullName) }
    Fail 'No unique EXE found. Specify the executable path relative to the extracted folder.'
}
function Assert-Stopped([string]$root) {
    foreach ($process in Get-CimInstance Win32_Process -ErrorAction Stop) {
        if ($process.ExecutablePath -and $process.ExecutablePath.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase)) {
            Fail "Close the portable application before modifying it: $($process.Name)"
        }
    }
}
function Remove-OwnedTree([string]$root) {
    if (Test-Path -LiteralPath $root) { $null = @(Safe-Entries $root); [IO.Directory]::Delete($root, $true) }
}
function State([string]$root, [string]$backup) {
    $m = Read-Manifest $root
    $previous = Read-Manifest $backup
    $executable = $null
    $version = $null
    if ($m -and $m.version -and $m.executable) {
        $path = Join-Path $root (Relative-Path $m.executable)
        # Reject reparse points along the actual launch path, not just its root.
        Check-Ancestors ([IO.Path]::GetDirectoryName($path))
        $item = Check-Item $path
        if ($item -and !$item.PSIsContainer) { $executable = $path; $version = [string]$m.version }
    }
    return @{ version = $version; executable = $executable; rollback = [bool]($previous -and $previous.version) }
}
try {
    if ($inputData.sourceId -notmatch '^[a-zA-Z0-9_-]{1,80}$') { Fail 'Invalid portable source ID.' }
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
    $backup = Join-Path $parent ('.updainium-previous-' + $inputData.sourceId)
    if ($root -ieq $backup -or $root.StartsWith($backup + '\', [StringComparison]::OrdinalIgnoreCase)) { Fail 'Invalid installation directory.' }
    $algorithm = [Security.Cryptography.SHA256]::Create()
    try { $key = [BitConverter]::ToString($algorithm.ComputeHash([Text.Encoding]::UTF8.GetBytes($root.ToUpperInvariant()))).Replace('-', '') } finally { $algorithm.Dispose() }
    $mutex = [Threading.Mutex]::new($false, "Local\UpdainiumPortable-$key")
    $locked = $false
    try {
        try { $locked = $mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $locked = $true }
        if (!$locked) { Fail 'Another portable operation is in progress.' }
        $old = Read-Manifest $root
        $previous = Read-Manifest $backup
        if (!(Test-Path -LiteralPath $root) -and $previous) {
            # Recover a directory swap interrupted after the old version was moved.
            [IO.Directory]::Move($backup, $root)
            $old = Read-Manifest $root
            $previous = $null
        }
        if ($inputData.operation -eq 'status') { State $root $backup | ConvertTo-Json -Compress; exit 0 }
        if ($inputData.operation -notin @('install', 'rollback', 'uninstall')) { Fail 'Unsupported portable operation.' }
        Assert-Stopped $root
        if ($old) { $null = @(Safe-Entries $root) }
        if ($previous) { $null = @(Safe-Entries $backup) }
        if ($inputData.operation -eq 'rollback' -and (!$previous -or !$previous.version)) { Fail 'No previous portable version is available.' }
        if ($inputData.operation -eq 'uninstall' -and (!$old -or !$old.version)) { Fail 'No managed portable version is installed.' }
        if ((Test-Path -LiteralPath $backup) -and !$previous) { Fail 'Backup location is already occupied.' }
        [IO.Directory]::CreateDirectory($parent) | Out-Null
        $stage = Join-Path $parent ('.updainium-stage-' + [Guid]::NewGuid().ToString('N'))
        $retired = Join-Path $parent ('.updainium-retired-' + [Guid]::NewGuid().ToString('N'))
        [IO.Directory]::CreateDirectory($stage) | Out-Null
        $committed = $false
        $oldMoved = $false
        $backupMoved = $false
        try {
            $manifest = @{ schema = 1; sourceId = $inputData.sourceId; version = $null; executable = $null; files = @() }
            if ($inputData.operation -eq 'install') {
                if (!$inputData.version -or $inputData.archive -notmatch '\.zip$') { Fail 'A versioned ZIP release is required.' }
                if ((Hash $inputData.archive) -ne $inputData.sha256) { Fail 'Downloaded ZIP checksum changed.' }
                Extract-Zip $inputData.archive $stage
                $top = @(Get-ChildItem -LiteralPath $stage -Force)
                if ($top.Count -eq 1 -and $top[0].PSIsContainer) {
                    $wrapped = $top[0].FullName
                    foreach ($child in @(Get-ChildItem -LiteralPath $wrapped -Force)) {
                        if (Test-Path -LiteralPath (Join-Path $stage $child.Name)) { Fail 'Conflicting nested ZIP root.' }
                        Move-Item -LiteralPath $child.FullName -Destination $stage
                    }
                    [IO.Directory]::Delete($wrapped)
                }
                $manifest.version = [string]$inputData.version
                $manifest.executable = Choose-Executable $stage ([string]$inputData.executable) $old
                $manifest.files = @(Safe-Tree $stage | ForEach-Object {
                    $relative = Relative-Path (Rel $stage $_.FullName)
                    @{ path = $relative; sha256 = (Hash $_.FullName) }
                })
            } elseif ($inputData.operation -eq 'rollback') {
                $manifest.version = $previous.version
                $manifest.executable = $previous.executable
                $manifest.files = @($previous.files)
                foreach ($f in $previous.files) {
                    $relative = Relative-Path $f.path
                    $from = Join-Path $backup $relative
                    if (!(Test-Path -LiteralPath $from -PathType Leaf) -or (Hash $from) -ne $f.sha256) { Fail "Backup package file is missing or modified: $relative" }
                    Copy-Safe $from (Join-Path $stage $relative)
                }
            }
            Preserve-Data $root $old $stage
            Write-Manifest $stage $manifest
            Assert-Stopped $root
            if ($previous) { [IO.Directory]::Move($backup, $retired); $backupMoved = $true }
            if (Test-Path -LiteralPath $root) { [IO.Directory]::Move($root, $backup); $oldMoved = $true }
            [IO.Directory]::Move($stage, $root)
            $committed = $true
        } finally {
            if (!$committed) {
                if ($oldMoved -and !(Test-Path -LiteralPath $root)) { [IO.Directory]::Move($backup, $root) }
                if ($backupMoved -and !(Test-Path -LiteralPath $backup)) { [IO.Directory]::Move($retired, $backup) }
                Remove-OwnedTree $stage
            } else {
                if ($backupMoved) { try { Remove-OwnedTree $retired } catch { [Console]::Error.WriteLine($_.Exception.Message) } }
                if ($oldMoved -and !$old) { try { Remove-OwnedTree $backup } catch { [Console]::Error.WriteLine($_.Exception.Message) } }
            }
        }
        State $root $backup | ConvertTo-Json -Compress
    } finally {
        if ($locked) { $mutex.ReleaseMutex() }
        $mutex.Dispose()
    }
} catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }
