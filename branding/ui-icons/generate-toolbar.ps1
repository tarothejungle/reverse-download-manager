# Toolbar glyphs use 2-unit rounded strokes to match the approved header icons.
# Render at 4x resolution before downsampling to keep small curves smooth.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$scale = 256.0 / 24.0
$pen = [System.Drawing.Pen]::new([System.Drawing.Color]::White, 2 * $scale)
$pen.StartCap = $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
$pen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round

function Line($g, $x1, $y1, $x2, $y2) {
    $g.DrawLine($pen, [single]($x1 * $scale), [single]($y1 * $scale), [single]($x2 * $scale), [single]($y2 * $scale))
}

function RoundedSquare($g, $x, $y) {
    $path = [System.Drawing.Drawing2D.GraphicsPath]::new()
    try {
        $r = $scale
        $x *= $scale; $y *= $scale; $size = 7 * $scale
        $path.AddArc($x, $y, 2 * $r, 2 * $r, 180, 90)
        $path.AddArc($x + $size - 2 * $r, $y, 2 * $r, 2 * $r, 270, 90)
        $path.AddArc($x + $size - 2 * $r, $y + $size - 2 * $r, 2 * $r, 2 * $r, 0, 90)
        $path.AddArc($x, $y + $size - 2 * $r, 2 * $r, 2 * $r, 90, 90)
        $path.CloseFigure()
        $g.DrawPath($pen, $path)
    } finally { $path.Dispose() }
}

try {
    foreach ($name in 'funnel', 'sort', 'bulk', 'plus', 'grid', 'chrome') {
        $large = [System.Drawing.Bitmap]::new(256, 256)
        $g = [System.Drawing.Graphics]::FromImage($large)
        $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
        try {
            switch ($name) {
                'funnel' {
                    $points = [System.Drawing.PointF[]]@(
                        [System.Drawing.PointF]::new(22 * $scale, 3 * $scale),
                        [System.Drawing.PointF]::new(2 * $scale, 3 * $scale),
                        [System.Drawing.PointF]::new(10 * $scale, 12.46 * $scale),
                        [System.Drawing.PointF]::new(10 * $scale, 19 * $scale),
                        [System.Drawing.PointF]::new(14 * $scale, 21 * $scale),
                        [System.Drawing.PointF]::new(14 * $scale, 12.46 * $scale)
                    )
                    $g.DrawPolygon($pen, $points)
                }
                'sort' {
                    Line $g 17 4 17 20; Line $g 13 16 17 20; Line $g 21 16 17 20
                    Line $g 7 4 7 20; Line $g 3 8 7 4; Line $g 11 8 7 4
                }
                'bulk' {
                    Line $g 3 17 5 19; Line $g 5 19 9 15
                    Line $g 3 7 5 9; Line $g 5 9 9 5
                    foreach ($y in 6, 12, 18) { Line $g 13 $y 21 $y }
                }
                'plus' { Line $g 5 12 19 12; Line $g 12 5 12 19 }
                'grid' {
                    RoundedSquare $g 3 3; RoundedSquare $g 14 3
                    RoundedSquare $g 3 14; RoundedSquare $g 14 14
                }
                'chrome' {
                    $g.DrawEllipse($pen, 2 * $scale, 2 * $scale, 20 * $scale, 20 * $scale)
                    $g.DrawEllipse($pen, 8 * $scale, 8 * $scale, 8 * $scale, 8 * $scale)
                    Line $g 12 8 21.17 8; Line $g 3.95 6.06 8.54 14
                    Line $g 10.88 21.94 15.46 14
                }
            }
            $small = [System.Drawing.Bitmap]::new(64, 64)
            $resize = [System.Drawing.Graphics]::FromImage($small)
            try {
                $resize.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
                $resize.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
                $resize.DrawImage($large, 0, 0, 64, 64)
                $bytes = [byte[]]::new(64 * 64 * 4)
                for ($y = 0; $y -lt 64; $y++) {
                    for ($x = 0; $x -lt 64; $x++) {
                        $i = ($y * 64 + $x) * 4
                        $bytes[$i] = $bytes[$i + 1] = $bytes[$i + 2] = 255
                        $bytes[$i + 3] = $small.GetPixel($x, $y).A
                    }
                }
                [IO.File]::WriteAllBytes((Join-Path $PSScriptRoot "$name-64.rgba"), $bytes)
                Write-Host "Generated $name-64.rgba"
            } finally { $resize.Dispose(); $small.Dispose() }
        } finally { $g.Dispose(); $large.Dispose() }
    }
} finally { $pen.Dispose() }
