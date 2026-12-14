<# Generate application formats from the selected original without modifying it. #>
param([string]$Source = 'assets/branding/zhiyu-git/icon.png')
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$sourcePath = if ([IO.Path]::IsPathRooted($Source)) { [IO.Path]::GetFullPath($Source) } else { [IO.Path]::GetFullPath((Join-Path $repoRoot $Source)) }
$outputRoot = Join-Path $repoRoot 'assets/branding/zhiyu-git'
$imageSource = [Drawing.Image]::FromFile($sourcePath)
$frames = [Collections.Generic.SortedDictionary[int,byte[]]]::new()
try {
    if ($imageSource.Width -ne $imageSource.Height) { throw 'The selected application icon must be square.' }
    foreach ($edge in @(16,20,24,32,40,48,64,128,256,512)) {
        $bitmap = [Drawing.Bitmap]::new($edge, $edge, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        $stream = [IO.MemoryStream]::new()
        try {
            $graphics.Clear([Drawing.Color]::Transparent)
            $graphics.CompositingMode = [Drawing.Drawing2D.CompositingMode]::SourceCopy
            $graphics.CompositingQuality = [Drawing.Drawing2D.CompositingQuality]::HighQuality
            $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $graphics.DrawImage($imageSource, [Drawing.Rectangle]::new(0,0,$edge,$edge), 0,0,$imageSource.Width,$imageSource.Height,[Drawing.GraphicsUnit]::Pixel)
            $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
            $frames[$edge] = $stream.ToArray()
        } finally { $stream.Dispose(); $graphics.Dispose(); $bitmap.Dispose() }
    }
} finally { $imageSource.Dispose() }
[IO.File]::WriteAllBytes((Join-Path $outputRoot 'app-icon.png'), $frames[512])
[IO.File]::WriteAllBytes((Join-Path $outputRoot 'window-icon.png'), $frames[256])
foreach ($entry in @(@{name='logo.svg';edge=512}, @{name='mark.svg';edge=128})) {
    $encoded = [Convert]::ToBase64String($frames[$entry.edge])
    $svg = '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="512" height="512" viewBox="0 0 512 512"><image width="512" height="512" xlink:href="data:image/png;base64,'+$encoded+'"/></svg>'
    [IO.File]::WriteAllText((Join-Path $outputRoot $entry.name), $svg, [Text.UTF8Encoding]::new($false))
}
$icoFrames = @($frames.Keys | Where-Object { $_ -le 256 })
$ico = [IO.MemoryStream]::new()
$writer = [IO.BinaryWriter]::new($ico)
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$icoFrames.Count)
    $offset = 6 + 16 * $icoFrames.Count
    foreach ($edge in $icoFrames) {
        $dimension = if ($edge -eq 256) { 0 } else { $edge }
        $writer.Write([byte]$dimension)
        $writer.Write([byte]$dimension)
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$frames[$edge].Length)
        $writer.Write([uint32]$offset)
        $offset += $frames[$edge].Length
    }
    foreach ($edge in $icoFrames) { $writer.Write([byte[]]$frames[$edge]) }
    $writer.Flush()
    [IO.File]::WriteAllBytes((Join-Path $outputRoot 'icon.ico'), $ico.ToArray())
} finally { $writer.Dispose(); $ico.Dispose() }
$outputs = @('app-icon.png','window-icon.png','logo.svg','mark.svg','icon.ico') | ForEach-Object {
    [ordered]@{file=$_;sha256=(Get-FileHash -LiteralPath (Join-Path $outputRoot $_) -Algorithm SHA256).Hash.ToLowerInvariant()}
}
[ordered]@{source='icon.png';source_sha256=(Get-FileHash -LiteralPath $sourcePath -Algorithm SHA256).Hash.ToLowerInvariant();selected_candidate='B';ico_sizes=$icoFrames;outputs=@($outputs)} | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $outputRoot 'generated.json') -Encoding utf8
Write-Output ('Generated PNG, SVG and '+$icoFrames.Count+' ICO frames from the selected original.')
