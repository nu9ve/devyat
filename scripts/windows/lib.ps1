# Lo que comparten los scripts de Windows de Stalker. Cada uno lo carga con: . (Join-Path $PSScriptRoot 'lib.ps1')
$ErrorActionPreference = 'Stop'
$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Dist = Join-Path $Repo 'dist\windows'
$CoreScripts = Join-Path $Repo 'vendor\nu9ve-core\scripts\windows'
$AppProject = Join-Path $Repo 'apps\windows\Stalker\Stalker.csproj'
$SetupProject = Join-Path $Repo 'apps\windows\Stalker.Setup\Stalker.Setup.csproj'
$Identity = 'app.nu9ve.stalker'
$DevSubject = 'CN=nu9ve dev (local)'

# La única fuente de la versión: <Version> de Stalker.csproj. El paquete le suma su revisión.
function Get-StalkerVersion {
    [xml]$project = Get-Content $AppProject -Raw -Encoding UTF8
    $version = @($project.Project.PropertyGroup | Where-Object { $_.Version } | Select-Object -First 1)[0].Version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "La <Version> de $AppProject («$version») debe tener tres números (x.y.z)." }
    return $version
}

function Assert-Native([string]$What) {
    if ($LASTEXITCODE -ne 0) { throw "$What falló (código $LASTEXITCODE)." }
}

function Assert-Dotnet {
    if (-not (Get-Command dotnet -ErrorAction SilentlyContinue)) { throw 'No encuentro dotnet. Instala el SDK de .NET 10: https://dotnet.microsoft.com/download' }
    $sdks = @(& dotnet --list-sdks | Where-Object { $_ -match '^(\d+)\.' -and [int]$Matches[1] -ge 10 })
    if ($sdks.Count -eq 0) { throw 'Falta el SDK de .NET 10 (dotnet --list-sdks no lo muestra).' }
}

# cargo con el compilador que fija la carpeta. Se dice antes de compilar, en vez de dejar que rustup lo baje sin avisar.
function Assert-Rust([string]$Folder) {
    # rustup deja cargo en ~\.cargo\bin, que una terminal nueva no siempre tiene en el PATH.
    $bin = if ($env:CARGO_HOME) { Join-Path $env:CARGO_HOME 'bin' } else { Join-Path $env:USERPROFILE '.cargo\bin' }
    if ((Test-Path $bin) -and -not (Get-Command cargo -ErrorAction SilentlyContinue)) { $env:PATH = "$bin;$env:PATH" }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'No encuentro cargo. Instala Rust para MSVC con rustup: https://rustup.rs' }
    $file = Join-Path $Folder 'rust-toolchain.toml'
    $channel = [regex]::Match((Get-Content $file -Raw -Encoding UTF8), '(?m)^channel\s*=\s*"([^"]+)"').Groups[1].Value
    if (-not $channel) { throw "$file no dice su channel." }
    $rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
    if (-not (Test-Path (Join-Path $rustup "toolchains\$channel-x86_64-pc-windows-msvc"))) {
        throw "Falta el compilador de Rust $channel que pide ${file}: rustup toolchain install $channel --profile minimal -c rustfmt -c clippy"
    }
}

# El certificado con que firma package-msix.ps1 del core: el vigente más nuevo de ese sujeto. Nada si no hay.
function Get-SigningCertificate([string]$Subject) {
    return Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Subject -eq $Subject -and $_.NotAfter -gt (Get-Date) } |
        Sort-Object NotAfter -Descending | Select-Object -First 1
}

# Los procesos de esa carpeta instalada: la app, su motor y lo que otra app haya abierto de él.
function Get-StalkerProcesses([string]$Folder) {
    return @(Get-Process -Name 'Stalker', 'stalker-engine' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith("$Folder\", [StringComparison]::OrdinalIgnoreCase) })
}
