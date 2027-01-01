# Run only on a fresh GitHub-hosted Windows runner. Never install on a developer PC.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:SILQO_RUNNER -ne 'github-hosted') {
    throw 'This installation check requires a fresh GitHub-hosted runner.'
}
$root = Join-Path $env:LOCALAPPDATA 'Programs\Silqo'
$exe = Join-Path $root 'silqo.exe'
$link = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Silqo.lnk'
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Silqo'
$setup = (Resolve-Path -LiteralPath 'dist\Silqo-setup-windows-x64.exe').Path
$browser = Get-Item -LiteralPath 'dist\Silqo-windows-x64.exe'
if ((Test-Path -LiteralPath $root) -or (Test-Path -LiteralPath $link) -or (Test-Path -LiteralPath $uninstall)) {
    throw 'Silqo already exists on this runner.'
}
$version = (Get-Item -LiteralPath $setup).VersionInfo
if ($version.ProductName -ne 'Silqo' -or $version.ProductVersion -ne $browser.VersionInfo.ProductVersion) {
    throw 'Setup version does not match the payload.'
}
$process = Start-Process -FilePath $setup -ArgumentList '/S' -WindowStyle Hidden -Wait -PassThru
if ($process.ExitCode -ne 0) { throw "Setup exited with $($process.ExitCode)" }
if ((Get-FileHash -LiteralPath $exe).Hash -ne (Get-FileHash -LiteralPath $browser.FullName).Hash) {
    throw 'The installed EXE differs from the release EXE.'
}
$info = Get-ItemProperty -LiteralPath $uninstall
if ($info.DisplayVersion -ne $version.ProductVersion -or $info.InstallLocation -ne $root -or
    -not (Test-Path -LiteralPath (Join-Path $root 'Uninstall.exe'))) {
    throw 'Missing Silqo application registration.'
}
if (-not (Test-Path -LiteralPath $link)) { throw 'Missing Start menu shortcut.' }
if ($info.HelpLink -ne 'https://github.com/Vanilla-SilQ-HD/Silqo/issues' -or
    $info.URLUpdateInfo -ne 'https://github.com/Vanilla-SilQ-HD/Silqo/releases' -or
    $info.EstimatedSize -le 0 -or $info.Language -notin @(1033,1049)) {
    throw 'Missing Silqo support links, language or estimated size.'
}
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
if ($shortcut.TargetPath -ne $exe) { throw 'The Start menu shortcut has the wrong target.' }
if (-not (Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\RegisteredApplications' -Name 'Silqo')) {
    throw 'Missing RegisteredApplications entry.'
}
Write-Output "Silqo $($version.ProductVersion) per-user install verified"
