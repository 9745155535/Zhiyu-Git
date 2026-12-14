<#
.SYNOPSIS
将已编译的枝域 Git 程序打成 ZIP 或 MSI，不修改用户配置。
.EXAMPLE
.\scripts\windows\package.ps1 -Format All
.EXAMPLE
.\scripts\windows\package.ps1 -Format All -BinaryPath target\debug\gitcomet.exe -OutputDirectory target\installer-smoke
#>
param(
    [ValidateSet('Portable', 'Msi', 'All')]
    [string]$Format = 'Portable',
    [string]$BinaryPath = 'target/release/gitcomet.exe',
    [string]$OutputDirectory = 'dist/local',
    [string]$WixBin = 'target/tools/wix3141',
    [string]$Version = '',
    [switch]$OfficialRelease,
    [switch]$Force
)
$ErrorActionPreference = 'Stop'
$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
function Resolve-PackagePath([string]$Path) {
    if ([IO.Path]::IsPathRooted($Path)) { return [IO.Path]::GetFullPath($Path) }
    return [IO.Path]::GetFullPath((Join-Path $repoRoot $Path))
}
$binary = Resolve-PackagePath $BinaryPath
$destination = Resolve-PackagePath $OutputDirectory
$wixTools = Resolve-PackagePath $WixBin
if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
    throw "程序尚未编译：$binary。先运行 scripts/windows/dev.ps1 release。"
}
$cargoText = Get-Content -LiteralPath (Join-Path $repoRoot 'Cargo.toml') -Raw
$workspaceVersion = [regex]::Match($cargoText, '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"').Groups[1].Value
if (-not $Version) { $Version = $workspaceVersion }
if ($Version -notmatch '^([0-9]+)\.([0-9]+)\.([0-9]+)$' -or
    [int]$Matches[1] -gt 255 -or [int]$Matches[2] -gt 255 -or [int]$Matches[3] -gt 65535) {
    throw '安装包版本必须为 major.minor.patch，前两段不超过 255，第三段不超过 65535。'
}
if ($Format -in @('Msi','All')) {
    foreach ($tool in @('candle.exe','light.exe','WixUIExtension.dll')) {
        if (-not (Test-Path -LiteralPath (Join-Path $wixTools $tool) -PathType Leaf)) {
            throw "缺少 WiX 3 构建工具 $tool，请用 -WixBin 指定 WiX 3.14.1 的目录。"
        }
    }
}
$binaryHash = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash.ToLowerInvariant()
$packageName = "枝域 Git-$Version-windows-x64-$($binaryHash.Substring(0,12))"
$stage = Join-Path $repoRoot ("target/package-" + [guid]::NewGuid().ToString('N'))
$payload = Join-Path $stage 'payload'
$portable = Join-Path $stage $packageName
New-Item -ItemType Directory -Force -Path $payload,$portable,$destination | Out-Null
Copy-Item -LiteralPath $binary -Destination (Join-Path $payload 'gitcomet.exe')
Copy-Item -LiteralPath $binary -Destination (Join-Path $portable '枝域 Git.exe')
foreach ($file in @('LICENSE-AGPL-3.0','NOTICE')) {
    Copy-Item -LiteralPath (Join-Path $repoRoot $file) -Destination $portable
}
Copy-Item -LiteralPath (Join-Path $repoRoot 'docs/licenses/LICENSE-WIX-TOOLSET.txt') -Destination $portable
$head = (& git -C $repoRoot rev-parse HEAD).Trim()
if ($LASTEXITCODE) { throw '无法读取打包时的源码检出信息。' }
$dirty = [bool](& git -C $repoRoot status --porcelain)
if ($LASTEXITCODE) { throw '无法核对打包工作树是否干净。' }
$ciSource = $env:GITHUB_ACTIONS -eq 'true' -and $env:GITHUB_SHA -eq $head -and -not $dirty
if ($OfficialRelease) {
    $releaseBinary = [IO.Path]::GetFullPath((Join-Path $repoRoot 'target/release/gitcomet.exe'))
    if (-not $ciSource -or $env:GITHUB_REPOSITORY -cne '9745155535/Zhiyu-Git' -or
        $env:GITHUB_WORKFLOW_REF -notmatch '^9745155535/Zhiyu-Git/\.github/workflows/zhiyu-release\.yml@refs/(heads|tags)/' -or
        $binary -ine $releaseBinary -or $Version -cne $workspaceVersion -or $Force) {
        throw '正式包仅允许发布工作流在匹配 GitHub SHA 的干净检出上使用 release 构建生成，且不允许覆盖旧包。'
    }
    $bytes = [IO.File]::ReadAllBytes($binary)
    if ($bytes.Length -lt 256) { throw '正式包需要有效的 Windows x64 GUI 程序。' }
    $pe = [BitConverter]::ToInt32($bytes, 0x3c)
    if ($pe -lt 0 -or $pe + 94 -gt $bytes.Length -or
        [BitConverter]::ToUInt32($bytes, $pe) -ne 0x4550 -or
        [BitConverter]::ToUInt16($bytes, $pe + 4) -ne 0x8664 -or
        [BitConverter]::ToUInt16($bytes, $pe + 24 + 68) -ne 2) {
        throw '正式包需要 Windows x64 GUI 子系统程序。'
    }
    $resource = [Diagnostics.FileVersionInfo]::GetVersionInfo($binary)
    if ($resource.ProductName -ne '枝域 Git' -or $resource.FileDescription -ne '枝域 Git' -or
        $resource.ProductVersion -notmatch ('^' + [regex]::Escape($Version) + '(\D|$)')) {
        throw '正式程序的名称或版本资源与发布版本不一致。'
    }
}
$metadata = [ordered]@{
    product = '枝域 Git'
    version = $Version
    architecture = 'x64'
    binary_sha256 = $binaryHash
    binary_last_write_utc = (Get-Item -LiteralPath $binary).LastWriteTimeUtc.ToString('o')
    packaging_checkout = @{ commit = $head; dirty = $dirty }
    binary_source_verified = [bool]($OfficialRelease -and $ciSource)
    build_kind = if ($OfficialRelease) { 'official-release' } else { 'development' }
    signed = $false
    source = 'https://github.com/9745155535/Zhiyu-Git'
    packaged_at_utc = [DateTime]::UtcNow.ToString('o')
    note = if ($OfficialRelease) { 'GitHub 发布工作流在此干净检出上编译 release 后生成的正式包；未经数字签名。' } else { '开发包使用传入的可执行文件；检出信息不能单独证明该文件由此源码编译。未经数字签名，分发前应验收最新构建。' }
}
$metadataPath = Join-Path $portable 'BUILD.json'
$metadata | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $metadataPath -Encoding utf8
$buildLabel = if ($OfficialRelease) { '正式发行版' } else { '开发构建' }
$buildNotice = if ($OfficialRelease) { '此包为未签名的正式发行版；构建来源及文件指纹见 BUILD.json。' } else { '此包为未签名的开发构建；构建文件指纹见 BUILD.json。' }
@"
枝域 Git Windows x64 $buildLabel

运行 枝域 Git.exe，界面默认中文，可在设置中切换语言。
需要 Git for Windows；程序会在未找到 Git 时提供设置入口。
可直接创建工作空间，或添加项目、扫描父目录、导入 IDEA 配置。
添加项目默认使用原目录；共用目录会共享分支、文件和暂存区。
需要隔离时可批量创建独立副本，仅使用本地分支的已提交版本，无需联网。
已暂存、未暂存、未跟踪文件及贮藏记录留在原目录，不带入新副本。
独立副本请在显示的工作目录中开发；工作空间不会自动隔离服务端口和数据库。
工作空间和草稿由程序另行保存，更换程序文件不会清空这些数据。
$buildNotice
"@ | Set-Content -LiteralPath (Join-Path $portable 'README.zh-CN.txt') -Encoding utf8
$artifacts = [Collections.Generic.List[string]]::new()
function Prepare-PackageOutput([string]$Path) {
    if (Test-Path -LiteralPath $Path) {
        if ($OfficialRelease) { throw "正式包已存在，不允许覆盖：$Path。" }
        if (-not $Force) { throw "包已存在：$Path。请换一个输出目录，或使用 -Force 覆盖此开发包。" }
        Remove-Item -LiteralPath $Path -Force
    }
}
if ($Format -in @('Portable','All')) {
    $zip = Join-Path $destination "$packageName-portable.zip"
    Prepare-PackageOutput $zip
    Compress-Archive -Path (Join-Path $portable '*') -DestinationPath $zip
    $artifacts.Add($zip)
}
if ($Format -in @('Msi','All')) {
    $msi = Join-Path $destination "$packageName.msi"
    Prepare-PackageOutput $msi
    $wixObject = Join-Path $stage 'gitcomet-idea.wixobj'
    Push-Location $repoRoot
    try {
        & (Join-Path $wixTools 'candle.exe') -nologo -arch x64 "-dVersion=$Version" "-dCargoTargetBinDir=$payload" "-dBuildMetadataFile=$metadataPath" -out $wixObject (Join-Path $repoRoot 'crates/gitcomet/wix/main.wxs')
        if ($LASTEXITCODE) { throw "WiX 编译失败，退出码：$LASTEXITCODE" }
        & (Join-Path $wixTools 'light.exe') -nologo -spdb -ext (Join-Path $wixTools 'WixUIExtension.dll') -cultures:zh-cn -out $msi $wixObject
        if ($LASTEXITCODE) { throw "MSI 链接或校验失败，退出码：$LASTEXITCODE" }
    } finally { Pop-Location }
    $artifacts.Add($msi)
}
$artifacts | ForEach-Object {
    $hash = (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$_.sha256", "$hash  $([IO.Path]::GetFileName($_))`n", [Text.UTF8Encoding]::new($false))
    [ordered]@{ artifact = $_; sha256 = $hash; bytes = (Get-Item -LiteralPath $_).Length }
} | ConvertTo-Json -Depth 3
