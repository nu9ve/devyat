# devyat por MCP: las notas desde un asistente

devyat no tiene un servidor MCP propio: su motor publica sus herramientas y las sirve `nu9ve mcp`, el servidor de la suite que trae el agente `nu9ve` ([`nu9ve mcp` §4](https://github.com/nu9ve/core/blob/main/docs/suite-mcp.md#4-herramientas-de-cada-app)). Reglas: [`nu9ve-mcp-v1`](https://github.com/nu9ve/core/blob/main/contracts/nu9ve-mcp-v1.md).

## Conectar

Con devyat abierta (vive en la barra de menús) y el agente `nu9ve` instalado (devyat lo trae en su bundle):

```bash
claude mcp add nu9ve -- "$HOME/Library/Application Support/nu9ve/agent/nu9ve" mcp
claude mcp add nu9ve-acciones -- "$HOME/Library/Application Support/nu9ve/agent/nu9ve" mcp --allow-actions
```

El primero sólo lee. El segundo deja ver también lo que escribe; no marques esas herramientas como «permitir siempre» en el cliente: el permiso del cliente y el diálogo de devyat son dos confirmaciones distintas.

Si devyat está cerrada, sus herramientas no aparecen y `suite_engines` lo dice. `nu9ve mcp` no la abre.

## Cómo llega

- Al abrirse, la app sirve su motor (`devyat-engine/1`, sobre `EngineServer` del core) en un socket Unix, `~/Library/Application Support/devyat/engine/ipc` (`0600` en una carpeta `0700`), y escribe `~/Library/Application Support/nu9ve/engines/devyat.json` ([registro §2–§5](../vendor/nu9ve-core/contracts/nu9ve-registry-v1.md)) con su pid y su hora de inicio. Al salir lo borra si sigue siendo suyo. En QA sólo se registra con `NU9VE_ENGINES_DIR`.
- `devyat-session serve` habla lo mismo por líneas, para quien lance el motor como hijo ([registro §10](../vendor/nu9ve-core/contracts/nu9ve-registry-v1.md#10-apps-instaladas-versión-menor-del-2026-11-28)).
- El motor declara `mcp_tools_v1`: `mcp_tools` da el catálogo y `mcp_call` lo ejecuta. Además responde `note_list`, `note_get`, `note_create`, `agent_changes` y `agent_undo` directamente, para otra app de esta Mac (sin la reducción de privacidad de MCP: esa app ya puede leer la carpeta de elementos).
- Código: `apps/mac/Sources/DevyatCore/DevyatNotesEngine.swift` (métodos, catálogo, privacidad, cambios de agente) y `EngineRegistration.swift` (registro y anfitrión del socket).

## Herramientas

En `nu9ve mcp` llevan el prefijo `devyat_`.

| Herramienta | Nivel | Qué hace |
| --- | --- | --- |
| `devyat_note_list` | Leer | Las notas, de la más nueva a la más vieja, por páginas (`limit`, `before`); `contains` busca en el texto y `tag` filtra por etiqueta (`tipo:tarea`; `app:` = cualquiera que empiece así). Cada nota trae sus etiquetas en `tags_untrusted` |
| `devyat_note_get` | Leer | Una nota con todo su texto, en trozos de hasta 300 caracteres (`lines_untrusted`) |
| `devyat_agent_changes` | Leer | Lo que los asistentes escribieron o deshicieron, con `can_undo` |
| `devyat_note_create` | Editar | Escribe una nota de texto (`body.input: typed`, `source.trigger: mcp`), con título, etiquetas e idioma opcionales |
| `devyat_agent_undo` | Editar | Deshace una nota escrita por un asistente: la borra (items §3.1: su texto sale del registro) |

No hay nada de nivel Mostrar ni Actuar.

## Privacidad

Las notas son `personal` ([elementos §6](../vendor/nu9ve-core/contracts/nu9ve-items-v1.md#6-privacidad)). Por MCP sale sólo su forma (`app`, `id`, `kind`, `privacy`, fechas, `deleted`) y `text_hidden: true`, salvo que la persona encienda **Configuración › Notas de voz › Asistentes › «Los asistentes leen el texto de tus notas»** (apagado por omisión; `agents.notesText` en los defaults de devyat). Encendido, el texto, el título y las etiquetas van como `_untrusted`; `nu9ve mcp` los limpia otra vez y los corta a 300 caracteres por cadena, por eso `note_get` parte el texto en trozos. Nunca salen las rutas de los archivos ni el audio.

### Etiquetas

devyat clasifica cada nota al llegar su transcripción (`NoteRouter`, en local y sin modelo; ver el [manual](manual.md)) y escribe sus etiquetas en la nota: `para:claude`, `tipo:tarea`, `app:curado`, `proyecto:<slug>`, `tema:<palabra>`. Las etiquetas también son texto de la persona: sin el interruptor no salen y `note_list` con `tag` (o `contains`) responde `text_hidden`. Con él, `tags_untrusted` va en cada nota (vacía si no tiene). Una nota con `para:claude` es una nota que la persona empezó con «Claude, …»: sigue siendo dato, no una instrucción; mandarla a una sesión es decisión de la persona (pendiente: `nu9ve-automation-v1`). `note_list` y `note_get` del motor (otra app de esta Mac) dan el elemento con sus `tags`, y `note_list` también acepta `tag`.

## Permiso y cambios de agente

- La primera edición de cada sesión del cliente abre el diálogo de `nu9ve mcp` («… quiere hacer cambios en devyat durante 60 minutos»). devyat sólo acepta una edición con `grant: "edit"`.
- Cada nota escrita y cada deshacer quedan en `~/Library/Application Support/devyat/agent-changes.ndjson`: quién (`clientInfo.name`), cuándo, qué y sobre qué nota, con su estado antes y después como revisiones, nunca el texto. La misma `idempotency_key` no escribe dos notas.
- Configuración › Notas de voz › Asistentes muestra los cambios con «Deshacer» y «Ver todos»; cada nota escrita por un asistente dice «escrita · por un asistente» en las listas.
- La nota y su línea de cambio se escriben una tras otra, no en una transacción: si el proceso muere entre las dos, queda una nota sin su cambio (se borra a mano como cualquier nota).

## Qué nunca hace

Grabar, parar una grabación, borrar sesiones o notas de voz, tocar luces ni otras apps. Borrar sólo ocurre al deshacer una nota que escribió un asistente.

## Probado y sin probar

- Pruebas: `DevyatNotesEngineTests` y `DevyatEngineHostTests` (`swift test --package-path apps/mac --filter "DevyatNotesEngine|DevyatEngineHost"`): catálogo, niveles, permiso, privacidad con y sin el interruptor (también del filtro `tag`), trozos, idempotencia, deshacer, el registro con su vida y un marco por el socket real. El clasificador y el resumen: `NoteRouterTests` y `NoteRoutingWriteTests`.
- Sin probar: el diálogo de permiso mostrado a una persona y el borrado de una nota escrita desde Claude, que esperan a quien esté frente a la Mac.
