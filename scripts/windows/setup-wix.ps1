<#
.SYNOPSIS
准备本仓库 MSI 打包使用的 WiX 3.14.1 工具，不修改系统 PATH。
#>
param([string]$Destination = 'target/tools/wix3141')
$ErrorActionPreference = 'Stop'
$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$archive = Join-Path $repoRoot 'target/wix314-binaries.zip'
$expectedHash = '6ac824e1642d6f7277d0ed7ea09411a508f6116ba6fae0aa5f2c7daa2ff43d31'
$url = 'https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip'
if (-not (Test-Path -LiteralPath $archive)) {
    New-Item -ItemType Directory -Force -Path (Split-Path $archive -Parent) | Out-Null
    Invoke-WebRequest -Uri $url -OutFile $archive
}
$actualHash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actualHash -ne $expectedHash) {
    throw "WiX 压缩包校验失败：$archive。请移除此缓存后重新下载。"
}
$toolDirectory = if ([IO.Path]::IsPathRooted($Destination)) {
    [IO.Path]::GetFullPath($Destination)
} else { [IO.Path]::GetFullPath((Join-Path $repoRoot $Destination)) }
Expand-Archive -LiteralPath $archive -DestinationPath $toolDirectory -Force
foreach ($file in @('candle.exe','light.exe','WixUIExtension.dll','LICENSE.TXT')) {
    if (-not (Test-Path -LiteralPath (Join-Path $toolDirectory $file) -PathType Leaf)) {
        throw "WiX 工具包中缺少 $file。"
    }
}
[ordered]@{ version = '3.14.1'; directory = $toolDirectory; archive_sha256 = $actualHash; source = $url } |
    ConvertTo-Json | Set-Content -LiteralPath (Join-Path $toolDirectory 'gitcomet-tool.json') -Encoding utf8
Write-Output "WiX 3.14.1 已准备好：$toolDirectory"
