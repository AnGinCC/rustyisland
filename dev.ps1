# Build, replace the add-on's exe that rustyfiles runs, and start it again.
cargo build --release -p rustyisland
if ($LASTEXITCODE) { exit 1 }
taskkill /f /im rustyisland.exe 2>$null
$dst = Get-ChildItem "$env:LOCALAPPDATA\rustyfiles-addons\rustyisland" -Directory | Sort-Object Name | Select-Object -Last 1
$exe = Join-Path $dst.FullName "rustyisland.exe"
Copy-Item target\release\rustyisland.exe $exe -Force
Start-Process $exe
