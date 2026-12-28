[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Dll,
    [Parameter(Mandatory=$true)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$source = Join-Path $PSScriptRoot 'InputStatus.cs'
$out = (Resolve-Path -LiteralPath $OutputDirectory).Path
$hash = (Get-FileHash -LiteralPath $Dll -Algorithm SHA256).Hash
$info = Join-Path $out 'BuildInfo.cs'
$exe = Join-Path $out 'RustDeskInputStatus.exe'
$content = 'namespace RustDeskIosInput { internal static class BuildInfo { internal const string DllHash = "' + $hash + '"; } }'
[IO.File]::WriteAllText($info, $content, [Text.Encoding]::ASCII)
& $compiler /nologo /target:winexe /platform:x64 /optimize+ /codepage:65001 /warn:4 /warnaserror+ /reference:System.Windows.Forms.dll /reference:System.Drawing.dll "/out:$exe" $source $info
if ($LASTEXITCODE -ne 0) { throw "InputStatus compile failed ($LASTEXITCODE)." }
Write-Host "Status application SHA-256 $((Get-FileHash -LiteralPath $exe).Hash)"
