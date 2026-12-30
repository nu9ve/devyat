# Compila devyat para Windows: íconos, motor, agente de la suite y app autocontenida, en Release.
# La versión sale de <Version> en apps\windows\Devyat\Devyat.csproj, y sólo de ahí.
#   build\icons\stalker\            íconos por variante y logos del MSIX (nu9ve-icon-v1 §4), si faltan o el core cambió
#   engine\target\release\          devyat-engine.exe, con el Rust de engine\rust-toolchain.toml
#   agent\target\release\           nu9ve.exe, el agente que devyat ofrece instalar, de la copia fijada del core
#   build\ThirdParty.txt            las licencias de terceros, que «Acerca de» abre
#   dist\windows\app\               la app publicada, con el motor y el agente a un lado: se abre sin instalar
#
# Uso: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\build.ps1 [-SkipEngine] [-SkipApp]
#   -SkipEngine usa el motor y el agente ya compilados. -SkipApp deja la app a package-msix.ps1.
param([switch]$SkipEngine, [switch]$SkipApp)
. (Join-Path $PSScriptRoot 'lib.ps1')
. (Join-Path $CoreScripts 'private-paths.ps1')
# Lo que se compila aquí se reparte: no debe llevar la carpeta de quien lo compiló.
Set-PrivatePaths $Repo 'devyat'
$version = Get-DevyatVersion
Write-Output "devyat $version"
if (-not $SkipApp) { Assert-Dotnet }

# 1. Íconos. SOURCE cambia cada vez que se vuelve a fijar el core, y con él puede cambiar el dibujo.
$icons = Join-Path $Repo 'build\icons'
$logo = Join-Path $icons 'stalker\bender\msix\Square44x44Logo.png'
$original = Join-Path $icons 'stalker\original\app.ico'
$pinned = Get-Item (Join-Path $Repo 'vendor\nu9ve-core\SOURCE')
if (-not (Test-Path $logo) -or -not (Test-Path $original) -or (Get-Item $logo).LastWriteTimeUtc -lt $pinned.LastWriteTimeUtc) {
    & (Join-Path $CoreScripts 'make-icons.ps1') -App stalker -Out $icons
    if (-not (Test-Path $original)) { throw "El generador no dejó el ícono original en $original." }
}

# 2. Motor y agente.
$engine = Join-Path $Repo 'engine\target\release\devyat-engine.exe'
$agent = Join-Path $Repo 'agent\target\release\nu9ve.exe'
if (-not $SkipEngine) {
    foreach ($part in @(
            @{ Name = 'El motor'; Folder = 'engine'; Arguments = @('-p', 'devyat-engine', '--bin', 'devyat-engine') },
            @{ Name = 'El agente'; Folder = 'agent'; Arguments = @('-p', 'nu9ve-mcp', '--bin', 'nu9ve') })) {
        $folder = Join-Path $Repo $part.Folder
        Assert-Rust $folder
        Push-Location $folder
        try {
            $arguments = @('build', '--release', '--locked') + $part.Arguments
            & cargo @arguments
            Assert-Native $part.Name
        } finally { Pop-Location }
    }
}
foreach ($file in $engine, $agent) {
    if (-not (Test-Path $file)) { throw "Falta ${file}: corre build.ps1 sin -SkipEngine." }
}

# 3. Las licencias de lo que va dentro, también del Setup: MIT, BSD e ISC las piden en cada copia. Lee lo que ya bajaron
#    cargo y NuGet.
Assert-Dotnet
Assert-Rust (Join-Path $Repo 'engine')
foreach ($project in $AppProject, $SetupProject) {
    & dotnet restore $project -r win-x64 --nologo -v quiet
    Assert-Native 'dotnet restore'
}
& py -3 -I (Join-Path $Repo 'vendor\nu9ve-core\scripts\nu9ve_notices.py') (Join-Path $Repo 'build\ThirdParty.txt') --app devyat --target x86_64-pc-windows-msvc `
    --workspace (Join-Path $Repo 'engine\Cargo.toml') --workspace (Join-Path $Repo 'agent\Cargo.toml') `
    --assets (Join-Path (Split-Path -Parent $AppProject) 'obj\project.assets.json') `
    --assets (Join-Path (Split-Path -Parent $SetupProject) 'obj\project.assets.json')
Assert-Native 'nu9ve_notices.py'

# 4. App. Su .csproj copia los íconos, los sonidos, el motor y el agente que encuentra.
if (-not (Test-Path (Join-Path $Repo 'build\sounds'))) {
    Write-Warning 'Sin build\sounds: devyat no suena. El paquete de sonidos lo exporta el core (nu9ve-sound-v1 §4 y §9).'
}
if (-not $SkipApp) {
    $app = Join-Path $Dist 'app'
    if (Test-Path $app) { Remove-Item -Recurse -Force $app }
    & dotnet publish $AppProject -c Release -r win-x64 -o $app
    Assert-Native 'dotnet publish'
    foreach ($file in 'devyat.exe', 'devyat.pri', 'devyat-engine.exe', 'nu9ve.exe') {
        if (-not (Test-Path (Join-Path $app $file))) { throw "El publish no dejó $file en $app." }
    }
    Write-Output "App: $app\devyat.exe"
}
