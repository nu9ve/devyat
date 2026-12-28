# Arma el MSIX de Stalker y StalkerSetup.exe, el instalador de un solo archivo que lo lleva dentro.
#   1. build.ps1 -SkipApp: íconos, motor y agente.
#   2. package-msix.ps1 del core: publica la app, llena el manifiesto, registra los logos, empaqueta y firma en
#      dist\windows\stalker-<versión>.<revisión>-x64.msix. La versión sale de Stalker.csproj; la revisión sólo sube.
#   3. El mismo script publica el Setup en dist\windows\setup: un solo .exe con el paquete, su SHA-256 y, con un
#      certificado de desarrollo, su parte pública, que la persona puede confiar desde el Setup.
# Firma con el certificado de desarrollo de la suite, CN=nu9ve dev (local), o con el de -Subject, que ya debe estar en
# CurrentUser\My. No pide administrador: confiar en el certificado es otro paso (trust-dev-cert.ps1 del core).
#
# Uso: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\package-msix.ps1 [-NoSign] [-Subject 'CN=…']
#        [-Revision N] [-SkipEngine] [-NoSetup]
#   -NoSign sólo valida el manifiesto, en dist\windows\unsigned: Windows no instala ese paquete, y no hay Setup.
param([switch]$NoSign, [string]$Subject = '', [int]$Revision = 0, [switch]$SkipEngine, [switch]$NoSetup)
. (Join-Path $PSScriptRoot 'lib.ps1')
if ($Subject -eq '') { $Subject = $DevSubject }
Assert-Dotnet
# El core crea el de desarrollo si no existe. Uno que se pide por su nombre no se inventa.
if (-not $NoSign -and $Subject -ne $DevSubject -and -not (Get-SigningCertificate $Subject)) {
    throw "No hay un certificado vigente «$Subject» en CurrentUser\My."
}

& (Join-Path $PSScriptRoot 'build.ps1') -SkipApp -SkipEngine:$SkipEngine
$package = @{
    Name = 'stalker'; Executable = 'Stalker'; Project = $AppProject; Identity = $Identity
    Manifest = Join-Path $Repo 'apps\windows\Package\AppxManifest.template.xml'
    Version = Get-StalkerVersion; Revision = $Revision; Subject = $Subject; Dist = $Dist
    Assets = Join-Path $Repo 'build\icons\stalker\bender\msix'
}
if ($NoSign) { $package.NoSign = $true } else { $package.Sign = $true }
if (-not $NoSign -and -not $NoSetup) { $package.SetupProject = $SetupProject }
& (Join-Path $CoreScripts 'package-msix.ps1') @package
