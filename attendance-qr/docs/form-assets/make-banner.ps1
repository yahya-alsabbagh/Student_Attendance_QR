# يولّد صورة رأس الفورم (1600×400): خلفية كحلية + شعار + عنوان
Add-Type -AssemblyName System.Drawing
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$logo = [System.Drawing.Image]::FromFile((Join-Path $root 'logo.jpg'))
$W = 1600; $H = 400
$bmp = New-Object System.Drawing.Bitmap $W, $H
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = 'AntiAlias'; $g.TextRenderingHint = 'AntiAliasGridFit'; $g.InterpolationMode = 'HighQualityBicubic'
$navy = [System.Drawing.Color]::FromArgb(27, 42, 92)
$gold = [System.Drawing.Color]::FromArgb(196, 149, 43)
$g.Clear($navy)
# شريط ذهبي سفلي
$g.FillRectangle((New-Object System.Drawing.SolidBrush $gold), 0, ($H - 14), $W, 14)
# لوحة بيضاء مستديرة للشعار (يمين)
$box = 300; $bx = $W - $box - 70; $by = 40
$path = New-Object System.Drawing.Drawing2D.GraphicsPath
$r = 36
$path.AddArc($bx, $by, $r, $r, 180, 90); $path.AddArc($bx + $box - $r, $by, $r, $r, 270, 90)
$path.AddArc($bx + $box - $r, $by + $box - $r, $r, $r, 0, 90); $path.AddArc($bx, $by + $box - $r, $r, $r, 90, 90); $path.CloseFigure()
$g.FillPath([System.Drawing.Brushes]::White, $path)
$g.DrawImage($logo, ($bx + 10), ($by + 10), ($box - 20), ($box - 20))
# النصوص (عربي: من اليمين لليسار)
$fmt = New-Object System.Drawing.StringFormat
$fmt.FormatFlags = [System.Drawing.StringFormatFlags]::DirectionRightToLeft
$fmt.Alignment = 'Near'; $fmt.LineAlignment = 'Center'
$tx = $bx - 50
$rect1 = New-Object System.Drawing.RectangleF 60, 80, ($tx - 60), 130
$rect2 = New-Object System.Drawing.RectangleF 60, 215, ($tx - 60), 70
$f1 = New-Object System.Drawing.Font 'Segoe UI', 54, ([System.Drawing.FontStyle]::Bold), 'Pixel'
$f2 = New-Object System.Drawing.Font 'Segoe UI', 34, ([System.Drawing.FontStyle]::Regular), 'Pixel'
$t1 = -join ([char[]](0x062A,0x0633,0x062C,0x064A,0x0644,0x0020,0x0627,0x0644,0x0637,0x0644,0x0628,0x0629,0x0020,0x0648,0x0625,0x0635,0x062F,0x0627,0x0631,0x0020,0x0643,0x0648,0x062F,0x0020,0x0627,0x0644,0x062D,0x0636,0x0648,0x0631))
$t2 = -join ([char[]](0x062C,0x0627,0x0645,0x0639,0x0629,0x0020,0x0645,0x062F,0x064A,0x0646,0x0629,0x0020,0x0627,0x0644,0x0639,0x0644,0x0645,0x0020,0x00B7,0x0020,0x0628,0x063A,0x062F,0x0627,0x062F))
$g.DrawString($t1, $f1, [System.Drawing.Brushes]::White, $rect1, $fmt)
$g.DrawString($t2, $f2, (New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(232, 205, 140))), $rect2, $fmt)
$out = Join-Path $PSScriptRoot 'form-header.png'
$bmp.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
Write-Output $out
