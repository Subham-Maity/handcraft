$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.Drawing

$outDir = Join-Path $PSScriptRoot "..\..\crates\app\assets"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

$pngPath = Join-Path $outDir "icon.png"
$icoPath = Join-Path $outDir "icon.ico"

$size = 256
$bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$g.Clear([System.Drawing.Color]::Transparent)

# Rounded square in #A5D8F0
$bgColor = [System.Drawing.Color]::FromArgb(255, 0xA5, 0xD8, 0xF0)
$bgBrush = New-Object System.Drawing.SolidBrush($bgColor)

$margin = 16
$rectSize = $size - ($margin * 2)
$radius = 48
$diameter = $radius * 2

$path = New-Object System.Drawing.Drawing2D.GraphicsPath
$path.AddArc($margin, $margin, $diameter, $diameter, 180, 90)
$path.AddArc($margin + $rectSize - $diameter, $margin, $diameter, $diameter, 270, 90)
$path.AddArc($margin + $rectSize - $diameter, $margin + $rectSize - $diameter, $diameter, $diameter, 0, 90)
$path.AddArc($margin, $margin + $rectSize - $diameter, $diameter, $diameter, 90, 90)
$path.CloseFigure()

$g.FillPath($bgBrush, $path)

# Dark "H" in the centre (#1C1917)
$fgColor = [System.Drawing.Color]::FromArgb(255, 0x1C, 0x19, 0x17)
$fgBrush = New-Object System.Drawing.SolidBrush($fgColor)
$font = New-Object System.Drawing.Font("Segoe UI", 136, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
$fmt = New-Object System.Drawing.StringFormat
$fmt.Alignment = [System.Drawing.StringAlignment]::Center
$fmt.LineAlignment = [System.Drawing.StringAlignment]::Center

$textRect = New-Object System.Drawing.RectangleF(0, 4, $size, $size)
$g.DrawString("H", $font, $fgBrush, $textRect, $fmt)

$bmp.Save($pngPath, [System.Drawing.Imaging.ImageFormat]::Png)

$fmt.Dispose()
$font.Dispose()
$fgBrush.Dispose()
$path.Dispose()
$bgBrush.Dispose()
$g.Dispose()
$bmp.Dispose()

# Write ICO embedding the 256x256 PNG (byte by byte)
$pngBytes = [System.IO.File]::ReadAllBytes($pngPath)
$pngLen = $pngBytes.Length

$ms = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter($ms)

# ICONDIR header (6 bytes)
$bw.Write([UInt16]0) # Reserved
$bw.Write([UInt16]1) # Type: 1 = ICON
$bw.Write([UInt16]1) # Count: 1 image

# ICONDIRENTRY (16 bytes)
$bw.Write([Byte]0)   # Width: 0 means 256
$bw.Write([Byte]0)   # Height: 0 means 256
$bw.Write([Byte]0)   # ColorCount
$bw.Write([Byte]0)   # Reserved
$bw.Write([UInt16]1) # Planes
$bw.Write([UInt16]32)# BitCount
$bw.Write([UInt32]$pngLen) # BytesInRes
$bw.Write([UInt32]22)     # ImageOffset (6 + 16)

# PNG payload
$bw.Write($pngBytes)
$bw.Flush()

[System.IO.File]::WriteAllBytes($icoPath, $ms.ToArray())
$bw.Dispose()
$ms.Dispose()

Write-Host "Generated $pngPath and $icoPath ($pngLen bytes PNG)"
