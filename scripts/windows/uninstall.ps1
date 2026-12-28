# Quita Stalker de este usuario, igual que Configuración › Aplicaciones. Nunca borra grabaciones, notas ni ajustes: al
# terminar dice dónde quedaron. No cierra nada: con Stalker abierto o grabando, se detiene y lo dice.
#
# Uso: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\uninstall.ps1
. (Join-Path $PSScriptRoot 'lib.ps1')
$installed = Get-AppxPackage -Name $Identity
if (-not $installed) { Write-Output 'Stalker no está instalado.'; return }

# Quitar un paquete cierra sus procesos a la fuerza, y con ellos una grabación.
$open = Get-StalkerProcesses $installed.InstallLocation
if ($open.Count -gt 0) {
    throw "Stalker está abierto ($(($open | ForEach-Object { "$($_.Name) $($_.Id)" }) -join ', ')). Si graba, detén la grabación; luego elige Salir en su ícono y vuelve a correr esto."
}
$location = $installed.InstallLocation
Remove-AppxPackage -Package $installed.PackageFullName
Write-Output "Quitado: Stalker $($installed.Version)"

# El aviso a la suite de que está instalado (nu9ve-registry-v1 §10), sólo si es el de este paquete.
$record = Join-Path $env:LOCALAPPDATA 'nu9ve\installed\stalker.json'
if (Test-Path $record) {
    try { $bundle = (Get-Content $record -Raw -Encoding UTF8 | ConvertFrom-Json).bundle } catch { $bundle = '' }
    if ($bundle -eq $location) { Remove-Item $record }
}

$library = Join-Path ([Environment]::GetFolderPath('MyVideos')) 'Stalker'
Write-Output "Se conservan tus sesiones (por omisión en $library) y tus ajustes ($env:LOCALAPPDATA\Stalker)."
