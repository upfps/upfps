# Сборка выпуска на своём ПК (если не через GitHub Actions).
# Подписывает установщик ключом автообновления и пишет latest.json рядом с ним.
#
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Repo "<логин>/upfps"
#
# Ключ лежит вне проекта: %USERPROFILE%\.upfps-keys\updater.key (в репозиторий не попадает).

param(
    [Parameter(Mandatory = $true)][string]$Repo,
    [string]$Notes = "",
    [string]$Key = "$env:USERPROFILE\.upfps-keys\updater.key"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not (Test-Path $Key)) { throw "Нет ключа автообновления: $Key" }

$conf = Get-Content "src-tauri\tauri.conf.json" -Raw -Encoding UTF8 | ConvertFrom-Json
$version = $conf.version
$cargo = Select-String -Path "src-tauri\Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1
$npm = (Get-Content "package.json" -Raw -Encoding UTF8 | ConvertFrom-Json).version
if ($cargo.Matches[0].Groups[1].Value -ne $version -or $npm -ne $version) {
    throw "Версии не совпадают: tauri.conf.json $version, Cargo.toml $($cargo.Matches[0].Groups[1].Value), package.json $npm"
}

$env:TAURI_SIGNING_PRIVATE_KEY = (Get-Content $Key -Raw).Trim()
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
npm run tauri build
if ($LASTEXITCODE -ne 0) { throw "Сборка не удалась" }

$dir = "src-tauri\target\release\bundle\nsis"
$setup = Get-ChildItem $dir -Filter "*_${version}_x64-setup.exe" | Select-Object -First 1
if (-not $setup) { throw "Не нашёл установщик версии $version в $dir" }
$sig = Get-Content "$($setup.FullName).sig" -Raw

$latest = [ordered]@{
    version   = $version
    notes     = $Notes
    pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = [ordered]@{
        "windows-x86_64" = [ordered]@{
            signature = $sig.Trim()
            url       = "https://github.com/$Repo/releases/download/v$version/$($setup.Name)"
        }
    }
}
$json = $latest | ConvertTo-Json -Depth 5
[System.IO.File]::WriteAllText("$root\$dir\latest.json", $json, (New-Object System.Text.UTF8Encoding $false))

$hash = (Get-FileHash $setup.FullName -Algorithm SHA256).Hash
Write-Host ""
Write-Host "Готово: $($setup.FullName)"
Write-Host "SHA-256: $hash"
Write-Host "Выложить в выпуск v${version} на GitHub: $($setup.Name), $($setup.Name).sig, latest.json"
