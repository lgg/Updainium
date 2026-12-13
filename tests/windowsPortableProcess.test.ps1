# Synthetic process inventory; does not launch or terminate an application.
$ErrorActionPreference = 'Stop'
$source = Join-Path $PSScriptRoot '../src-tauri/src/portable.ps1'
$tokens = $null; $errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($source,[ref]$tokens,[ref]$errors)
if ($errors.Count) { throw ($errors | Out-String) }
$definition = $ast.Find({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq 'Classify-PortableProcess' },$true)
. ([scriptblock]::Create($definition.Extent.Text))
$names = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
$null = $names.Add('App.exe');$null = $names.Add('helper.exe')
$root = 'C:\Apps\Example'
function Assert-State($name,$path,$expected,[scriptblock]$resolve={ param($v) $v }) {
    $actual = Classify-PortableProcess $root $root $names $name $path $resolve
    if ($actual -ne $expected) { throw "Expected $expected for $name, got $actual" }
}
Assert-State 'App.exe' '' 'unknown'
Assert-State 'helper.exe' '' 'unknown'
Assert-State 'unrelated.exe' '' 'unrelated'
Assert-State 'App.exe' 'C:\Apps\Example\App.exe' 'running'
Assert-State 'App.exe' 'C:\Apps\Example2\App.exe' 'unrelated'
Assert-State 'App.exe' 'D:\Alias\App.exe' 'running' { 'C:\Apps\Example\App.exe' }
Assert-State 'App.exe' 'D:\Alias\App.exe' 'unknown' { $null }
Assert-State 'APP~1.EXE' '' 'unknown'
Assert-State 'App.exe' '\\?\C:\Apps\Example\App.exe' 'running'
Assert-State 'helper.exe' 'D:\Other\helper.exe' 'unrelated'
'10 process identity fixtures passed'
