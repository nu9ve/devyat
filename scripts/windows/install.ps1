# Instala devyat en este equipo de desarrollo: empaqueta, firma, instala con devyatSetup.exe --quiet y lo abre.
# El Setup cierra un devyat abierto con calma, y se niega si está grabando.
#
# Uso: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\install.ps1 [-NoOpen] [-SkipEngine] [-SkipPackage]
#   -SkipPackage instala el último devyatSetup.exe que dejó package-msix.ps1.
param([switch]$NoOpen, [switch]$SkipEngine, [switch]$SkipPackage)
. (Join-Path $PSScriptRoot 'lib.ps1')
if (-not $SkipPackage) { & (Join-Path $PSScriptRoot 'package-msix.ps1') -SkipEngine:$SkipEngine }
$exe = Join-Path $Dist 'setup\devyatSetup.exe'
if (-not (Test-Path $exe)) { throw "Falta ${exe}: corre sin -SkipPackage." }

# Sólo se lee: agregarlo pide administrador, y eso lo decide la persona.
$signer = (Get-AuthenticodeSignature $exe).SignerCertificate
if (-not $signer) { throw "$exe no está firmado: corre package-msix.ps1 sin -NoSign." }
$trusted = $signer.Subject -ne $signer.Issuer -or
    @('TrustedPeople', 'Root' | Where-Object { Test-Path "Cert:\LocalMachine\$_\$($signer.Thumbprint)" }).Count -gt 0
if (-not $trusted) {
    throw ("Windows todavía no confía en $($signer.Subject). Una sola vez, en PowerShell como administrador:`n" +
        "  powershell -NoProfile -ExecutionPolicy Bypass -File `"$CoreScripts\trust-dev-cert.ps1`" -Certificate `"$Dist\nu9ve-dev.cer`"`n" +
        'Después: scripts\windows\install.ps1 -SkipPackage')
}

$out = [System.IO.Path]::GetTempFileName(); $err = [System.IO.Path]::GetTempFileName()
try {
    # Es un programa de ventana: sin -Wait, PowerShell sigue sin esperar su código.
    $setup = Start-Process -FilePath $exe -ArgumentList '--quiet' -Wait -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
    Get-Content $out, $err -Encoding UTF8
    if ($setup.ExitCode -ne 0) { throw "devyatSetup.exe terminó con el código $($setup.ExitCode)." }
} finally { Remove-Item $out, $err -ErrorAction SilentlyContinue }

$installed = Get-AppxPackage -Name $Identity
if (-not $installed) { throw "El Setup terminó bien, pero Windows no muestra $Identity." }
Write-Output "Instalado: devyat $($installed.Version) en $($installed.InstallLocation)"

# El paquete de cuando la app se llamaba Stalker: para Windows es otra app, y quedarían dos. Sus datos no están en él.
$former = Get-AppxPackage -Name 'app.nu9ve.stalker'
if ($former) {
    if (@(Get-Process -Name 'Stalker', 'stalker-engine' -ErrorAction SilentlyContinue).Count -gt 0) {
        Write-Warning 'La versión anterior (Stalker) está abierta. Elige Salir en su ícono y vuelve a correr install.ps1 -SkipPackage para quitarla.'
        return
    }
    $former | Remove-AppxPackage
    Write-Output "Quitada: la versión anterior, Stalker $($former.Version). Sus grabaciones y ajustes se conservan."
}
if ($NoOpen) { return }
$loose = @(Get-Process -Name 'devyat' -ErrorAction SilentlyContinue | Where-Object { $_.Path -and -not $_.Path.StartsWith($installed.InstallLocation, [StringComparison]::OrdinalIgnoreCase) })
if ($loose.Count -gt 0) {
    Write-Warning "Hay un devyat sin instalar abierto ($($loose[0].Path)). Sólo corre un motor a la vez: sal de ése y abre el instalado desde Inicio."
    return
}
Start-Process "shell:AppsFolder\$($installed.PackageFamilyName)!devyat"
