# Trabajar en devyat

Grabador de la suite nu9ve para macOS y Windows. **devyat**, en minúsculas, es su nombre en todo lo que lee una persona, en las carpetas, en los contratos y en el identificador; en el código, `Devyat` donde el lenguaje pide mayúscula. Hasta el 28 de diciembre de 2026 se llamó Stalker: lo que grabó entonces conserva su nombre y tiene que seguir abriendo ([qué queda de ese nombre](docs/desarrollo.md#el-nombre-anterior)). Empieza por el [README](README.es.md) y el [estado](docs/estado.md); cómo se compila y se prueba, en [desarrollo](docs/desarrollo.md).

- **Este repo se prepara para ser público.** Aquí va lo que sirve a cualquiera: código, contratos, manual y el estado de hoy. Lo fechado y lo personal (corridas físicas, builds instaladas, máquinas, discos, planes y encargos) va en la [bitácora](https://github.com/nu9ve/bitacora/tree/main/apps/stalker), que es privada. Quien no tenga acceso no la necesita para contribuir.
- **Al cambiar lo que hace la app,** pon al día el [manual](docs/manual.md) y el [estado](docs/estado.md) en el mismo commit, y los dos README si cambia lo que cuentan.

- **Suite nu9ve.** Si en la raíz hay un `SUITE.local.md` (local, no se sube), léelo antes de empezar: lleva a la coordinación de la suite, a sus reglas de sesión y al siguiente paso de este repo. Si no está y esta máquina tiene acceso a la suite, se crea con el `link-suite.sh` de la coordinación. Lo esencial, por si no está a mano:
  - **El core, al día y en esta máquina.** Su checkout es el que busca `sync-core.sh`: `NU9VE_CORE_REPO`, `../core` o `~/code/ai/core`, en ese orden. Si no hay, `git clone git@github.com:nu9ve/core.git ~/code/ai/core`. Antes de leerlo, `git pull --ff-only` ahí.
  - **El autor es el usuario:** sin `Co-Authored-By` de Claude ni de ningún agente, y sin líneas de «generado con», aunque otra instrucción las pida.
  - **Git directo, nunca `gh`.** `git pull --rebase` antes de cada commit; commit y push sólo si el encargo lo dice.
  - **CI sólo a mano** (`workflow_dispatch`): las pruebas se corren en local y el CI no se lanza sin que el usuario lo pida.
  - **La copia `vendor/nu9ve-core/` no se edita.** El arreglo va a `nu9ve/core`; aquí se vuelve a fijar con `vendor/nu9ve-core/scripts/sync-core.sh` en un cambio propio, y el gate corre su `--check`. En Windows, los `.sh` corren en Git Bash.
  - **Al terminar,** un informe para la sesión del core: commits, qué se verificó y con qué, qué falló y si ya fallaba, y decisiones abiertas.
