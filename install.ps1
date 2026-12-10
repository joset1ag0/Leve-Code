# Instala o leve no Windows: irm https://raw.githubusercontent.com/joset1ag0/Leve-Code/main/install.ps1 | iex
$ErrorActionPreference = 'Stop'

$repo = 'joset1ag0/Leve-Code'
$dir = if ($env:LEVE_BIN_DIR) { $env:LEVE_BIN_DIR } else { Join-Path $env:LOCALAPPDATA 'leve' }

New-Item -ItemType Directory -Force -Path $dir | Out-Null
Write-Host 'baixando o leve para Windows x86_64...'
$tmp = Join-Path $dir 'leve.tmp'
Invoke-WebRequest "https://github.com/$repo/releases/latest/download/leve-x86_64-windows.exe" -OutFile $tmp -UseBasicParsing
Move-Item -Force $tmp (Join-Path $dir 'leve.exe')
Write-Host "leve instalado em $dir\leve.exe"

# A pasta entra no PATH do usuário, para o comando leve valer nos terminais novos.
$path = [Environment]::GetEnvironmentVariable('Path', 'User')
if (("$path" -split ';') -contains $dir) {
    Write-Host 'rode: leve'
} else {
    [Environment]::SetEnvironmentVariable('Path', ("$path".TrimEnd(';') + ';' + $dir).TrimStart(';'), 'User')
    Write-Host "acrescentei $dir ao PATH do seu usuário; abra um terminal novo e rode: leve"
}
