# Arma la descarga de devyat para Windows con el script común de la suite: un solo
# devyatSetup-<versión>-windows-x64.exe, su .sha256 y el manifiesto devyat-<versión>-windows.json, en dist\windows\release.
# Va firmado como CN=nu9ve.xyz, el certificado con que nu9ve firma sus descargas: tiene que estar en CurrentUser\My, y aquí
# no se crea. Nadie más responde por él, así que SmartScreen avisa y el Setup ofrece confiar en él. Para Windows, otra firma
# es otra app: este nombre no se cambia sin querer.
#
# Uso: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\release.ps1 [-SkipEngine] [-SkipPackage]
#   -SkipPackage arma la descarga con el último devyatSetup.exe que dejó package-msix.ps1.
# No publica nada: subirlo es otro paso, a mano.
param([switch]$SkipEngine, [switch]$SkipPackage)
. (Join-Path $PSScriptRoot 'lib.ps1')
if (-not $SkipPackage) { & (Join-Path $PSScriptRoot 'package-msix.ps1') -Subject 'CN=nu9ve.xyz' -SkipEngine:$SkipEngine }
Push-Location $Repo
try { & (Join-Path $CoreScripts 'release.ps1') -Name devyat -Title devyat -DataFolder 'Videos\devyat' -Dist $Dist } finally { Pop-Location }
