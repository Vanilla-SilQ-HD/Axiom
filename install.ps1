# Установить Silqo для текущего пользователя Windows. -CheckOnly только показывает выпуск.
# По умолчанию учитываются Preview. -Stable выбирает только стабильные версии.
[CmdletBinding()]
param([switch]$Stable, [switch]$CheckOnly)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$repo = 'Vanilla-SilQ-HD/Silqo'
$releases = "https://github.com/$repo/releases"
$name = 'Silqo-windows-x64.exe'

# Тот же порядок, что у Version и Release в src/update.rs.
# Файлы старых Preview используют общую с Axiom установку и сюда не подходят.
function Get-SilqoRelease {
    $items = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases?per_page=20" -UseBasicParsing
    $best = $null
    $number = '(?:0|[1-9][0-9]{0,8})'
    $version = "($number\.$number\.$number)"
    foreach ($item in $items) {
        if ($item.draft -ne $false) { continue }
        $assets = @($item.assets | Where-Object { $_.state -ceq 'uploaded' -and $_.size -gt 0 } | ForEach-Object { $_.name })
        if ($name -cnotin $assets -or 'SHA256SUMS.txt' -cnotin $assets) { continue }
        $tag = $item.tag_name
        if ($item.prerelease -eq $true) {
            if ($Stable -or 'NOTES.txt' -cnotin $assets) { continue }
            if ($tag -cnotmatch "^preview-$version-([1-9][0-9]{0,4})-[0-9a-fA-F]{7}\z") { continue }
            $build = [int]$Matches[2]
            if ($build -gt 65535) { continue }
        } elseif ($item.prerelease -eq $false -and $tag -cmatch "^v$version\z") {
            # Как в Version::cmp. С 1.0.0 стабильная версия старше любой её беты.
            $build = if ($Matches[1].StartsWith('0.')) { 0 } else { 65536 }
        } else { continue }

        $key = [version]"$($Matches[1]).$build"
        if ($null -eq $best -or $key -gt $best.Version) {
            $payload = @($item.assets | Where-Object { $_.name -ceq $name -and $_.state -ceq 'uploaded' -and $_.size -gt 0 })
            $best = [pscustomobject]@{ Version = $key; Tag = $tag; Payload = $payload }
        }
    }
    if ($null -eq $best) { throw "Нет подходящей сборки Silqo для Windows x64. Проверьте выпуски $releases" }
    if ($best.Payload.Count -ne 1) { throw "Нужен один файл $name в выпуске Silqo." }
    $digest = $best.Payload[0].digest
    if ($null -ne $digest -and ($digest -isnot [string] -or $digest -cnotmatch '^sha256:[0-9a-fA-F]{64}\z')) {
        throw 'Некорректная контрольная сумма GitHub.'
    }
    return $best
}

function Confirm-SilqoChecksum($digest, [string]$sum) {
    if ($null -ne $digest -and $digest -ne "sha256:$sum") {
        throw 'Контрольные суммы GitHub и SHA256SUMS.txt не совпали. Установка остановлена.'
    }
}

$release = Get-SilqoRelease
$tag = $release.Tag
$base = "$releases/download/$tag"
Write-Host "Silqo $tag"
Write-Host "$base/$name"
if ($CheckOnly) { return }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("silqo-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    $sums = Join-Path $tmp 'SHA256SUMS.txt'
    $download = Join-Path $tmp $name
    Invoke-WebRequest -Uri "$base/SHA256SUMS.txt" -OutFile $sums -UseBasicParsing
    $pattern = '^([A-Fa-f0-9]{64})\s+\*?' + [regex]::Escape($name) + '\z'
    $hashes = @(foreach ($line in Get-Content -LiteralPath $sums) {
        if ($line -cmatch $pattern) { $Matches[1] }
    })
    if ($hashes.Count -ne 1) { throw "В SHA256SUMS.txt нужна одна контрольная сумма для $name." }

    Confirm-SilqoChecksum $release.Payload[0].digest $hashes[0]
    Invoke-WebRequest -Uri "$base/$name" -OutFile $download -UseBasicParsing
    if ((Get-FileHash -LiteralPath $download -Algorithm SHA256).Hash -ne $hashes[0]) {
        throw 'Контрольная сумма Silqo не совпала. Установка остановлена.'
    }

    Write-Host 'Устанавливаю Silqo в профиль пользователя...'
    $process = Start-Process -FilePath $download -ArgumentList '--install' -Wait -PassThru
    $exe = Join-Path $env:LOCALAPPDATA 'Programs\Silqo\silqo.exe'
    if ($process.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $exe) -or
        (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $hashes[0]) {
        throw 'Не удалось установить Silqo. Закройте Silqo и повторите установку.'
    }
    Write-Host "Silqo установлен в $exe"
    Start-Process -FilePath $exe
}
finally {
    # Только два файла, созданных этой установкой, и пустой временный каталог.
    Remove-Item -LiteralPath $download, $sums -Force -ErrorAction SilentlyContinue
    if (-not (Get-ChildItem -LiteralPath $tmp -Force)) {
        Remove-Item -LiteralPath $tmp -ErrorAction SilentlyContinue
    }
}
