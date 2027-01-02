# Compilar y probar devyat

Lo que lee una persona dice **devyat**, siempre en minúsculas, y así se llaman el ejecutable, las carpetas, `devyat://` y
el identificador (`app.nu9ve.devyat`). En el código, los módulos y los tipos son `Devyat…`.

## Dónde está cada cosa

| Carpeta | Qué guarda |
| --- | --- |
| `apps/mac` | La app de Mac: `Package.swift`, `Sources`, `Tests` y `packaging` (Info.plist, permisos y la ventana del `.dmg`). Para Xcode, abre `apps/mac/Package.swift` |
| `apps/windows` | La app de Windows, en C# y WinUI 3 |
| `engine` | El motor en Rust de la versión de Windows |
| `agent` | El agente de la suite que va dentro de la app |
| `fixtures` | Las muestras que comparten las pruebas de Swift, de Rust y de los puentes |
| `scripts` | Armar, probar e instalar; los de Windows, en `scripts/windows` |
| `vendor` | La [copia del core](#la-copia-del-core); no se edita |

Todo se corre desde la raíz del repo.

## macOS

Requiere macOS 15 o posterior, Xcode con Swift 6 y:

- Rust, con la versión exacta de `agent/rust-toolchain.toml`: `rustup toolchain install <versión>`. Compila el agente
  de la suite, que va dentro de la app.
- `brew install librsvg imagemagick`, y Pillow y fontTools para Python: generan los íconos.
- La primera vez, `cargo fetch --locked --manifest-path agent/Cargo.toml`: el armado no usa la red.

```sh
zsh scripts/check.sh                    # gate: copia del core + pruebas de Swift
zsh scripts/install.sh                  # compila, instala en ~/Applications y abre
```

`install.sh` deja la última versión en `~/Applications/devyat.app`, así que
se abre desde Spotlight o Raycast como cualquier app, también por Stalker, ScreenBender o BendScreen
(`CFBundleAlternateNames` y `MDItemKeywords` en `Info.plist`). Si devyat estaba
abierto lo cierra como “Salir” (una grabación en curso se guarda primero) y
reabre la nueva. Correrlo cada vez que cambie el código. `build-app.sh` sólo
compila en `dist/` sin instalar. Genera los íconos desde la copia fijada del core
(`brand/scripts/make-icons.py stalker --out build/icons`, `nu9ve-icon-v1`; `build/` no entra a git):
ScreenBender es el ícono del paquete y el original va como recurso; `stalker` es la clave de los dos en el core. Hace falta
`rsvg-convert` y `magick` (`brew install librsvg imagemagick`), Pillow y fontTools. Incluye `devyat-session` firmado en
`devyat.app/Contents/MacOS/`; esa es la ruta estable para `stalker_executable`
en nüün. Si encuentra la app con su nombre anterior, `Stalker.app`, la cierra y la quita: quedaría duplicada. El sello `Nu9veBuildID` de «Acerca de» dice de qué commit salió.

**Firma estable, como nüün:** `install.sh` firma con el certificado de la release, «Developer ID Application», si hay
exactamente uno en el llavero: para macOS la app compilada y la del `.dmg` son la misma, y los permisos siguen al cambiar de una a otra.
No la notariza, que sólo hace falta para lo que otros descargan. Sin ese certificado, y siempre que corre solo, `build-app.sh` firma con la única identidad
«Apple Development» del llavero (por SHA-1, sin nombres en el log), salvo que
`DEVYAT_SIGNING_IDENTITY` o `NU9VE_SIGN_IDENTITY` digan otra; si no hay, usa el
certificado propio «devyat Local Development» (`zsh scripts/create-dev-certificate.sh`)
y, al final, ad hoc (`DEVYAT_AD_HOC=1` lo fuerza). Con ad hoc la firma cambia en cada
build y macOS trata cada build como una app nueva: los permisos (pantalla, micrófono,
teclado) dejan de valer. Al cambiar de identidad, o al renovar el certificado con otro
nombre, macOS los pide una vez más. El de pantalla puede quedarse atado a la firma anterior: sale encendido en Ajustes y
devyat no lo ve. Se borra con `tccutil reset ScreenCapture app.nu9ve.devyat` y se concede otra vez
([permisos](manual.md#permisos)). Para distribuir,
`zsh scripts/release.sh` compila desde un commit limpio, firma con Developer ID,
notariza y deja el `.dmg` con su manifiesto en `releases/`, sin publicarlo
(`--check` dice qué falta). Así salió la [0.6.0](https://github.com/nu9ve/devyat/releases/tag/v0.6.0). La app no está en sandbox.

**El instalador de la Mac** va dentro de la app ([`Installer`](../apps/mac/Sources/Devyat/Installer/DevyatInstaller.swift)), sobre
`Nu9veStage` del core: abierta desde su disco, devyat enseña la caja y se copia sola a Aplicaciones, o adonde ya esté. No
usa otro programa ni pide contraseña. El disco lleva sólo la app, sin el enlace a Aplicaciones: arrastrar es una opción dentro
de la caja, y al salir el disco se expulsa. El arte y la música son los del Setup de Windows
(`apps/windows/Devyat.Setup/Assets`); `build-app.sh` los copia al bundle, 5,6 MB los dos estilos.

La distribución sigue el idioma que declara la app, por ahora sólo español (`CFBundleLocalizations`).
La demo permite cambiar entre ES y EN mientras se instala. Al pulsar «Abrir», `CaseExit.swift` usa el tiempo de
reproducción de `open` que entrega el core. El acento está a 0,84 s en ambos estilos. La demo termina ahí sin
abrir una segunda copia. Para probar el arranque real, la copia instalada recibe `--no-install` aunque herede
la variable de entorno. La ventana del disco es una imagen y dice las dos
cosas. Cada estilo enseña su ícono, el que la app va a llevar.

```sh
open -n --env DEVYAT_INSTALLER=demo dist/devyat.app        # lo enseña sin instalar nada
open -n --env DEVYAT_INSTALLER=/ruta/absoluta dist/devyat.app   # instala ahí, para probar
DEVYAT_INSTALLER_PICTURES=/carpeta swift test --package-path apps/mac --filter InstallerTests   # cada página, en PNG
DEVYAT_WRITE_WINDOW=1 swift test --package-path apps/mac --filter InstallerTests                # redibuja la ventana del disco
```

Nunca con `DEVYAT_QA_ROOT`: en QA no hay instalador, y la copia del disco abre como la app y pide permisos.
`DEVYAT_INSTALLER_SILENT=1` lo abre sin sonido, y `--no-install` abre la app desde el disco. Instalar de verdad guarda el
ícono del estilo elegido; con una ruta de prueba también.

**Modo QA:** `DEVYAT_QA_ROOT=/ruta/absoluta` hace de carpeta de inicio para
presets, `library.json`, journals de retitle y la biblioteca por defecto
(`<raíz>/Movies/devyat`). QA conserva el ajuste de apertura al iniciar sesión, pero macOS lo apunta a la última copia
que se abrió, aunque sea la de `dist/`: después de probar una, vuelve a abrir la instalada.
Con la app instalada:
`DEVYAT_QA_ROOT=/tmp/devyat-qa ~/Applications/devyat.app/Contents/MacOS/Devyat`.
En QA, el tema y la sección de Configuración van al dominio `app.nu9ve.devyat.qa`, y
`DEVYAT_QA_OPEN=settings`, `about` o `scene` abre esa ventana al arrancar, y `note` o `record` empieza una nota o una grabación (para ver la burbuja y el contador sin teclas); `record-note` graba, toma una nota de 4 s en medio y para (para ver la nota en `screen.mov`); `record-note-after` detiene primero la grabación y la nota sigue 3 s más. En Windows sirven los mismos dos, y el video es `screen.mp4`.

`DEVYAT_QA_OPEN=panel` abre el panel de la barra, y `record-short` graba cinco segundos con el preset elegido y guarda. En Windows también.

**Capturas:** [`screens.json`](../screens.json) es el catálogo de pantallas (contrato `nu9ve-screens-v1` del core); las que llevan `product` son las del sitio. Con el checkout del core:

```sh
python3 ../core/scripts/nu9ve_screens.py check
python3 ../core/scripts/nu9ve_screens.py capture --app dist/devyat.app   # deja todo en .nu9ve-screens/, fuera de git
```

La app las muestra con `--qa-screens` ([`Screens.swift`](../apps/mac/Sources/Devyat/Screens.swift)): sus vistas de verdad sobre un
escritorio dibujado, con datos de muestra. Exige `DEVYAT_QA_ROOT`, no lee dispositivos ni la pantalla, y guarda el tema en esa
carpeta. En Windows falta: `devyat.exe` todavía no atiende `--qa-screens`, así que `panel` y `region` están en el catálogo sin
captura.

**Luces en QA:** devyat busca al agente en el registro
`<raíz>/Library/Application Support/nu9ve/engines`. Si allí no hay un agente con
`lights_v1`, la sección Luces queda oculta. Para usar un agente de prueba que ya
publica su registro en otra carpeta, indicar esa ruta absoluta en `NU9VE_ENGINES_DIR`.
Las órdenes que devyat le da al binario `nu9ve` en QA llevan siempre `NU9VE_AGENT_DIR`,
`NU9VE_ENGINES_DIR`, `NU9VE_INSTALLED_DIR` y `NU9VE_DEVICE_FILE`, bajo la raíz si no se indican.
La integración con nüün conserva su propio registro y catálogo. Para probar con
datos descartables, usar `NUUN_ENGINE` y `NU9VE_MEDIA_HOME` del entorno de prueba.

## Windows

Con el SDK de .NET 10, Rust para MSVC (rustup, con la versión de
`engine\rust-toolchain.toml`), el SDK de Windows y Git para Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\check.ps1         # el gate: copia del core, Rust y C#
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\build.ps1         # dist\windows\app\devyat.exe, sin instalar
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\package-msix.ps1  # el MSIX y dist\windows\setup\devyatSetup.exe
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\install.ps1       # empaqueta, instala y abre
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\uninstall.ps1     # lo quita; tus archivos se quedan
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\release.ps1       # la descarga, en dist\windows\release; no la publica
```

Además hacen falta las herramientas de C++ 14.52 o posteriores de Visual Studio, con su `VC\Redist`: el agente lleva dentro el
runtime que pide la voz a texto. Y Python 3 (`py -3`): escribe `ThirdParty.txt`, las licencias de lo que va dentro, que «Acerca de» abre. Los
binarios no llevan la carpeta de quien los compiló, y `release.ps1` se niega si alguno la nombra.

`release.ps1` firma con `CN=nu9ve.xyz`, que sólo tiene quien publica; los demás scripts, con el certificado de desarrollo
`CN=nu9ve dev (local)`, que se crea solo. Para Windows, otra firma u otro nombre es otra app: el Setup quita la anterior al
terminar.

El paquete va firmado con un certificado de desarrollo. La primera vez hay que decirle a Windows
que confíe en él, como administrador: `install.ps1` se detiene y muestra la orden exacta. El Setup
y los scripts nunca cierran un devyat que está grabando.

Cómo se reparten el motor y la app: [el motor en Windows](windows-engine-api.md).

## La copia del core

devyat fija una copia de [`nu9ve/core`](https://github.com/nu9ve/core) en [`vendor/nu9ve-core/`](../vendor/nu9ve-core/SOURCE),
declarada en [`vendor/nu9ve-core.paths`](../vendor/nu9ve-core.paths). No se edita: el arreglo va al core y aquí se vuelve a
fijar con `vendor/nu9ve-core/scripts/sync-core.sh [<commit>]`. Para compilar no hace falta otro repo; el `--check` del
gate sí compara contra un checkout del core, si lo hay.

## Con las otras apps

Una nüün o un Clipper de antes del 28 de diciembre de 2026 no ven las sesiones `.devyat`: instala primero las suyas. Con
una nüün anterior instalada, `realArchiverSeesANewSessionAsNotArchived` falla en el gate; `NUUN_ENGINE=/ruta/a/nuun-engine`
le da otra. Estas pruebas usan los motores de verdad con discos falsos, y piden un checkout de nüün en `DEVYAT_TEST_NUUN`:

```sh
python3 -I scripts/test-retitle-bridge.py       # el cambio de proyecto, con sesiones de los dos nombres
python3 -I scripts/test-contract-closure.py     # una revisión publicada por nüün, adoptada por Clipper
```

## El nombre anterior

La app se llamó Stalker hasta el 28 de diciembre de 2026. Todo lo que escribe hoy dice devyat; esto queda a propósito:

- **Lo que ya estaba grabado se lee igual.** Una sesión `.stalker`, con `producer: "stalker"` y `stalker-events/1`, se
  abre, se recupera y cambia de proyecto, y conserva su nombre (`…_STALKER_…[].stalker`): lo da su productor.
  `CaptureNames.swift` y `capture_names.rs` son el único lugar que conoce los dos nombres.
- **La primera vez que se abre, copia lo demás** (`FormerData.swift`, `FormerData.cs`): presets, escenas, preferencias,
  samples, y su mapa de controles, su idioma de notas y sus luces en la suite. Copia y no mueve; lo anterior queda intacto.
- **Las notas anteriores siguen en su carpeta** (`items/stalker`), que la nube y los otros equipos conocen por ese nombre.
  Se leen, se editan y se borran ahí; las nuevas van a `items/devyat`.
- **El cambio de proyecto con nüün conserva sus identificadores** (`stalker-coordinated-retitle/1`, `stalker_executable`,
  `STALKER_RETITLE_FIXTURE_*`): son de su [contrato](https://github.com/nu9ve/nuun/blob/main/docs/contracts/stalker-retitle-v1.md),
  y hay peticiones guardadas con ellos.
- **`stalker://` también abre la app,** por las páginas de la suite que lo guardaron, y al clasificar una nota se entiende
  «Stalker» dicho en voz alta.
- **`stalker` es la clave de los íconos** en la copia fijada del core.
