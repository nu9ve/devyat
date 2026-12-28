# Compilar y probar devyat

En el código la app se llama Stalker, su nombre hasta el 28 de diciembre de 2026. No cambian el identificador
(`app.nu9ve.stalker`), el ejecutable, `stalker://`, las carpetas ni los contratos: de ellos cuelgan los permisos, los ajustes
y las grabaciones de quien ya la usa. Lo que lee una persona dice **devyat**, siempre en minúsculas.

## macOS

Requiere macOS 15 o posterior, Xcode con Swift 6 y:

- Rust, con la versión exacta de `agent/rust-toolchain.toml`: `rustup toolchain install <versión>`. Compila el agente
  de la suite, que va dentro de la app.
- `brew install librsvg imagemagick`, y Pillow y fontTools para Python: generan los íconos.
- La primera vez, `cargo fetch --locked --manifest-path agent/Cargo.toml`: el armado no usa la red.

```sh
zsh scripts/check.sh                    # gate: copia del core + swift test
zsh scripts/install.sh                  # compila, instala en ~/Applications y abre
```

`install.sh` deja la última versión en `~/Applications/devyat.app`, así que
se abre desde Spotlight o Raycast como cualquier app. Si devyat estaba
abierto lo cierra como “Salir” (una grabación en curso se guarda primero) y
reabre la nueva. Correrlo cada vez que cambie el código. `build-app.sh` sólo
compila en `dist/` sin instalar. Genera los íconos desde la copia fijada del core
(`brand/scripts/make-icons.py stalker --out build/icons`, `nu9ve-icon-v1`; `build/` no entra a git):
ScreenBender es el ícono del paquete y «devyat», el original, va como recurso. Hace falta
`rsvg-convert` y `magick` (`brew install librsvg imagemagick`), Pillow y fontTools. Incluye `stalker-session` firmado en
`devyat.app/Contents/MacOS/`; esa es la ruta estable para `stalker_executable`
en nüün. Donde había un `Stalker.app`, el nombre de antes, `install.sh` lo cambia por un enlace a `devyat.app`: así sigue
sirviendo la ruta que nüün tenía guardada. El sello `Nu9veBuildID` de «Acerca de» dice de qué commit salió.

**Firma estable, como nüün:** `build-app.sh` firma con la única identidad
«Apple Development» del llavero (por SHA-1, sin nombres en el log), salvo que
`STALKER_SIGNING_IDENTITY` o `NU9VE_SIGN_IDENTITY` digan otra; si no hay, usa el
certificado propio «Stalker Local Development» (`zsh scripts/create-dev-certificate.sh`)
y, al final, ad hoc (`STALKER_AD_HOC=1` lo fuerza). Con ad hoc la firma cambia en cada
build y macOS trata cada build como una app nueva: los permisos (pantalla, micrófono,
teclado) dejan de valer. Al cambiar de identidad, o al renovar el certificado con otro
nombre, macOS los pide una vez más. Para distribuir,
`zsh scripts/release.sh` compila desde un commit limpio, firma con Developer ID,
notariza y deja el `.dmg` con su manifiesto en `releases/`, sin publicarlo
(`--check` dice qué falta). Nunca se ha corrido contra Apple. La app no está en sandbox.

**Modo QA:** `STALKER_QA_ROOT=/ruta/absoluta` hace de carpeta de inicio para
presets, `library.json`, journals de retitle y la biblioteca por defecto
(`<raíz>/Movies/Stalker`). QA conserva el ajuste de apertura al iniciar sesión, pero macOS lo apunta a la última copia
que se abrió, aunque sea la de `dist/`: después de probar una, vuelve a abrir la instalada.
Con la app instalada:
`STALKER_QA_ROOT=/tmp/stalker-qa ~/Applications/devyat.app/Contents/MacOS/Stalker`.
En QA, el tema y la sección de Configuración van al dominio `app.nu9ve.stalker.qa`, y
`STALKER_QA_OPEN=settings`, `about` o `scene` abre esa ventana al arrancar, y `note` o `record` empieza una nota o una grabación (para ver la burbuja y el contador sin teclas); `record-note` graba, toma una nota de 4 s en medio y para (para ver la nota en `screen.mov`).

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
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\build.ps1         # dist\windows\app\Stalker.exe, sin instalar
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\package-msix.ps1  # el MSIX y dist\windows\setup\devyatSetup.exe
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\install.ps1       # empaqueta, instala y abre
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\uninstall.ps1     # lo quita; tus archivos se quedan
```

El paquete va firmado con un certificado de desarrollo. La primera vez hay que decirle a Windows
que confíe en él, como administrador: `install.ps1` se detiene y muestra la orden exacta. El Setup
y los scripts nunca cierran un devyat que está grabando.

Cómo se reparten el motor y la app: [el motor en Windows](windows-engine-api.md).

## La copia del core

devyat fija una copia de [`nu9ve/core`](https://github.com/nu9ve/core) en [`vendor/nu9ve-core/`](../vendor/nu9ve-core/SOURCE),
declarada en [`vendor/nu9ve-core.paths`](../vendor/nu9ve-core.paths). No se edita: el arreglo va al core y aquí se vuelve a
fijar con `vendor/nu9ve-core/scripts/sync-core.sh [<commit>]`. Para compilar no hace falta otro repo; el `--check` del
gate sí compara contra un checkout del core, si lo hay.
