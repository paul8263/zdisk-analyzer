# Draw the ZDisk Analyzer application icon and write PNGs plus a multi-size ICO.
# Run from the repository root:
#   powershell -ExecutionPolicy Bypass -File scripts\generate-icon.ps1
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
$assets = Join-Path $root "assets"
New-Item -ItemType Directory -Path $assets -Force | Out-Null

function Color([string]$hex) {
    $r = [Convert]::ToInt32($hex.Substring(0, 2), 16)
    $g = [Convert]::ToInt32($hex.Substring(2, 2), 16)
    $b = [Convert]::ToInt32($hex.Substring(4, 2), 16)
    return [System.Drawing.Color]::FromArgb(255, $r, $g, $b)
}

function New-RoundedRectPath([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $path.AddArc($x, $y, $d, $d, 180, 90)
    $path.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $path.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $path.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-AnnularSectorPath([single]$cx, [single]$cy, [single]$rOut, [single]$rIn, [single]$startDeg, [single]$sweepDeg) {
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $outer = New-Object System.Drawing.RectangleF(($cx - $rOut), ($cy - $rOut), ($rOut * 2), ($rOut * 2))
    $inner = New-Object System.Drawing.RectangleF(($cx - $rIn), ($cy - $rIn), ($rIn * 2), ($rIn * 2))
    $path.AddArc($outer, $startDeg, $sweepDeg)
    $path.AddArc($inner, ($startDeg + $sweepDeg), (-$sweepDeg))
    $path.CloseFigure()
    return $path
}

function Render-Icon([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic

    $scale = $size / 256.0
    $g.ScaleTransform($scale, $scale)

    # Rounded-square tile with a dark vertical gradient.
    $tile = New-RoundedRectPath 6 6 244 244 54
    $bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.PointF(0, 0)),
        (New-Object System.Drawing.PointF(0, 256)),
        (Color "1D2838"),
        (Color "0A0E14"))
    $g.FillPath($bgBrush, $tile)

    # Subtle inner rim highlight.
    $rimPen = New-Object System.Drawing.Pen((Color "33445C"), 2.0)
    $rimPen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
    $g.DrawPath($rimPen, $tile)

    # Segmented usage ring (sunburst / disk-usage motif).
    $cx = 128.0
    $cy = 128.0
    $rOut = 94.0
    $rIn = 57.0
    $gap = 6.0
    $segments = @(
        @("4C8DFF", 94.0),
        @("F28E2B", 65.0),
        @("E15759", 55.0),
        @("3FB8AF", 45.0),
        @("59A14F", 37.0),
        @("EDC948", 28.0)
    )
    $angle = -90.0
    foreach ($seg in $segments) {
        $span = [double]$seg[1]
        $start = $angle + ($gap / 2.0)
        $path = New-AnnularSectorPath $cx $cy $rOut $rIn $start $span
        $brush = New-Object System.Drawing.SolidBrush((Color $seg[0]))
        $g.FillPath($brush, $path)
        $brush.Dispose()
        $path.Dispose()
        $angle += $span + $gap
    }

    # Center disc.
    $discBrush = New-Object System.Drawing.SolidBrush((Color "0B1017"))
    $g.FillEllipse($discBrush, ($cx - 47), ($cy - 47), 94, 94)
    $discPen = New-Object System.Drawing.Pen((Color "2A3850"), 2.0)
    $g.DrawEllipse($discPen, ($cx - 47), ($cy - 47), 94, 94)

    # Bold "Z" mark.
    $zPoints = @(
        (New-Object System.Drawing.PointF(101, 101)),
        (New-Object System.Drawing.PointF(155, 101)),
        (New-Object System.Drawing.PointF(155, 116)),
        (New-Object System.Drawing.PointF(126, 140)),
        (New-Object System.Drawing.PointF(155, 140)),
        (New-Object System.Drawing.PointF(155, 155)),
        (New-Object System.Drawing.PointF(101, 155)),
        (New-Object System.Drawing.PointF(101, 140)),
        (New-Object System.Drawing.PointF(130, 116)),
        (New-Object System.Drawing.PointF(101, 116))
    )
    $zBrush = New-Object System.Drawing.SolidBrush((Color "F2F6FC"))
    $g.FillPolygon($zBrush, $zPoints)

    $g.Dispose()
    return $bmp
}

foreach ($s in @(16, 24, 32, 48, 64, 128, 256)) {
    $bmp = Render-Icon $s
    $bmp.Save((Join-Path $assets "icon-$s.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}

# Pack the PNGs into a multi-resolution ICO file.
$icoSizes = @(16, 24, 32, 48, 64, 128, 256)
$entries = @()
foreach ($s in $icoSizes) {
    $ms = New-Object System.IO.MemoryStream
    $bmp = Render-Icon $s
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    $entries += , @($s, $ms.ToArray())
    $ms.Dispose()
}

$icoPath = Join-Path $assets "icon.ico"
$fs = [System.IO.File]::Create($icoPath)
$bw = New-Object System.IO.BinaryWriter($fs)
$bw.Write([uint16]0)
$bw.Write([uint16]1)
$bw.Write([uint16]$entries.Count)

$offset = 6 + 16 * $entries.Count
foreach ($entry in $entries) {
    $s = [int]$entry[0]
    $bytes = [byte[]]$entry[1]
    $dim = if ($s -ge 256) { 0 } else { $s }
    $bw.Write([byte]$dim)
    $bw.Write([byte]$dim)
    $bw.Write([byte]0)
    $bw.Write([byte]0)
    $bw.Write([uint16]1)
    $bw.Write([uint16]32)
    $bw.Write([uint32]$bytes.Length)
    $bw.Write([uint32]$offset)
    $offset += $bytes.Length
}
foreach ($entry in $entries) {
    $bw.Write([byte[]]$entry[1])
}
$bw.Dispose()
$fs.Dispose()

Write-Output "Icon assets written to $assets"
