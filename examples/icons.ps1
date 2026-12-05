$chars = 0xE0B0,0xE0B2,0xE0A0,0xF17C,0xF015,0xE711,0xEA60,0xF013,0xF121
$s = (($chars | ForEach-Object { [string][char]$_ + "  " }) -join "") + "`n"
$bytes = [System.Text.Encoding]::UTF8.GetBytes($s)
$out = [Console]::OpenStandardOutput()
$out.Write($bytes, 0, $bytes.Length)
$out.Flush()
