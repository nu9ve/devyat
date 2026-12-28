# El gate de Windows, par de scripts/check.sh: se corre a mano antes de cada commit. Tres partes a la vez, que no
# comparten carpetas de salida:
#   core     la copia fijada de nu9ve/core (sync-core.sh --check, con el bash de Git) y cargo fmt
#   rust     clippy y las pruebas de engine\, una tras otra: comparten engine\target
#   csharp   las pruebas de Stalker.Core y la compilación de la app y del Setup, una tras otra: comparten obj\
#
# Uso: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\check.ps1 [-Only core|rust|csharp]
#   Con -Only corre esa parte aquí mismo, con toda su salida.
param([ValidateSet('', 'core', 'rust', 'csharp')][string]$Only = '')
. (Join-Path $PSScriptRoot 'lib.ps1')
$engine = Join-Path $Repo 'engine'

# El bash de System32 es el de WSL: ve otras rutas y otros fines de línea.
function Find-GitBash {
    $folders = @("$env:ProgramFiles\Git", "$env:LOCALAPPDATA\Programs\Git")
    $git = Get-Command git -ErrorAction SilentlyContinue
    if ($git) {
        $folder = Split-Path -Parent $git.Source
        for ($i = 0; $i -lt 3 -and $folder; $i++) { $folders += $folder; $folder = Split-Path -Parent $folder }
    }
    $bash = $folders | ForEach-Object { Join-Path $_ 'bin\bash.exe' } | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $bash) { throw 'No encuentro el bash de Git para Windows, que corre sync-core.sh.' }
    return $bash
}

function Invoke-Core {
    Push-Location $Repo
    try {
        & (Find-GitBash) vendor/nu9ve-core/scripts/sync-core.sh --check
        Assert-Native 'sync-core.sh --check'
    } finally { Pop-Location }
    Assert-Rust $engine
    Push-Location $engine
    try { & cargo fmt --all --check; Assert-Native 'cargo fmt' } finally { Pop-Location }
}

function Invoke-Rust {
    Assert-Rust $engine
    Push-Location $engine
    try {
        & cargo clippy --workspace --all-targets --locked -- -D warnings
        Assert-Native 'cargo clippy'
        & cargo test --workspace --locked
        Assert-Native 'cargo test'
    } finally { Pop-Location }
}

function Invoke-CSharp {
    Assert-Dotnet
    & dotnet test (Join-Path $Repo 'apps\windows\Stalker.Core.Tests\Stalker.Core.Tests.csproj') --nologo
    Assert-Native 'dotnet test'
    # Sin motor: la otra parte lo está compilando, y copiarlo a la vez le cerraría el archivo.
    & dotnet build $AppProject --nologo -p:StalkerEngineProfile=sin-motor
    Assert-Native 'dotnet build de la app'
    & dotnet build $SetupProject --nologo
    Assert-Native 'dotnet build del Setup'
}

switch ($Only) {
    'core' { Invoke-Core; return }
    'rust' { Invoke-Rust; return }
    'csharp' { Invoke-CSharp; return }
}

$logs = Join-Path $Repo 'build\check'
New-Item -ItemType Directory -Force -Path $logs | Out-Null
$parts = foreach ($name in 'core', 'rust', 'csharp') {
    $process = Start-Process powershell -PassThru -NoNewWindow -WorkingDirectory $Repo `
        -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Only', $name `
        -RedirectStandardOutput (Join-Path $logs "$name.log") -RedirectStandardError (Join-Path $logs "$name.err.log")
    # Sin tomar el Handle ahora, PowerShell 5.1 pierde el código de salida.
    $null = $process.Handle
    @{ Name = $name; Process = $process }
}
$failed = @()
foreach ($part in $parts) {
    $part.Process.WaitForExit()
    if ($part.Process.ExitCode -eq 0) { Write-Output "bien   $($part.Name)"; continue }
    $failed += $part.Name
    Write-Output "FALLÓ  $($part.Name) (todo en $logs\$($part.Name).log y .err.log)"
    # cargo escribe sus errores en la salida de error; dotnet, en la normal.
    foreach ($log in "$($part.Name).log", "$($part.Name).err.log") {
        Get-Content (Join-Path $logs $log) -Tail 25 -Encoding UTF8 | ForEach-Object { "       $_" }
    }
}
if ($failed.Count -gt 0) { Write-Output "El gate no pasa: $($failed -join ', ')."; exit 1 }
Write-Output 'El gate pasa.'
