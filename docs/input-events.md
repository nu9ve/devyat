# Eventos de teclado, mouse y portapapeles

Stalker puede registrar qué se tecleó, qué combinaciones se usaron, dónde se
hizo clic, qué se copió y pegó, y qué app estaba al frente, en el mismo reloj
que el video. Clipper usa ese registro para mostrar teclas, comandos, copiar/
pegar y zooms. Contrato general: [clipper-contract.md](clipper-contract.md).

## Activar

**Configuración → Teclado y mouse**, por preset. Cada señal es independiente
y todo viene apagado; el preset **Tutorial** trae atajos, clics, scroll,
cursor y portapapeles (nombres).

| Señal | Opciones | Qué se guarda | Permiso |
| --- | --- | --- | --- |
| Teclado | No registrar | Nada | — |
| | Sólo atajos y teclas especiales | Combinaciones con ⌘/⌃, flechas, ⏎, ⎋, ⇥, ⌫, F-keys, modificadores. Texto normal = `typing` sin contenido (sólo ritmo) | Monitoreo de entrada |
| | Todo, incluido el texto | Además cada carácter escrito (`chars`) | Monitoreo de entrada |
| Clics | sí/no | Botón, doble/triple clic, modificadores (⌘+clic), posición | Ninguno conocido (verificar) |
| Scroll | sí/no | Desplazamiento agrupado cada 50 ms, posición | Ninguno conocido (verificar) |
| Cursor | sí/no | Posición a ≤ 60 Hz, sólo cuando se mueve | Ninguno conocido (verificar) |
| Portapapeles | No registrar | Nada | — |
| | Tipo y nombres de archivo | ⌘C/⌘X/⌘V y copias por menú: tipo, tamaño del texto, nombres+extensión de archivos | Monitoreo de entrada (para ⌘V y la hora exacta) |
| | Además vista previa del texto | Hasta 80 caracteres en una línea | Igual |

Sin el permiso de Monitoreo de entrada la grabación sigue: sin teclado y, si
el portapapeles está activo, sólo con copias detectadas por cambio (sin
pegados ni hora exacta). Aparece un aviso ⚠︎.

## Privacidad

- Apagado por defecto, por señal. El archivo vive sólo en la carpeta de sesión.
- **Secure Input** (campos de contraseña, Terminal con Secure Keyboard Entry):
  no se registra nada (teclas ni portapapeles) y queda un `gap` `secureInput`.
- **Apps excluidas** (por defecto gestores de contraseñas y Llavero): mientras
  están al frente no se registra nada (`gap` `excludedApp`). Editable.
- Portapapeles:
  - Nunca se guardan rutas completas, pesos ni el texto completo.
  - Contenido marcado como oculto o temporal por gestores de contraseñas
    (`org.nspasteboard.ConcealedType`, `TransientType`…) ni siquiera se lee:
    queda `redacted: "concealed"`.
  - En vista previa, texto con pinta de clave/token (`sk-…`, `ghp_…`, JWT,
    claves privadas, cadenas largas aleatorias) se omite: `redacted: "secretLike"`.
- El atajo ⌘⇧9 y el clic final sobre el ícono de la barra se eliminan.
- “Sólo atajos” no guarda códigos de tecla del texto: no se puede reconstruir.

## Costo

El callback del tap corre en un hilo propio: lee campos, guarda un struct
pequeño y regresa. Cada segundo una cola utility escribe las líneas **en
orden de tiempo**; los eventos de los últimos 1.5 s se retienen para poder
ordenar y quitar el clic de detener. El portapapeles sólo se lee justo
después de ⌘C/⌘X/⌘V (reintentos a 0.15/0.5/1.2 s porque la app escribe el
pasteboard un instante después) y con una comparación de `changeCount` por
segundo para copias sin atajo. Tráfico típico: < 1 MB por hora. Si macOS
deshabilita el tap por lentitud, se reactiva y queda un `gap` `tapDisabled`.

## events.ndjson

Una línea JSON por evento; la primera es el encabezado. **Las líneas están
en orden no decreciente de `t`** (`"ordered": true` en el encabezado); un
lector puede ordenar de forma estable por `t` igualmente. Una última línea
cortada por un crash se ignora.

```json
{"type":"header","schema":"stalker-events/1","timescale":1000000,"clock":"coremedia-host-clock","sessionID":"…","keyboard":"all","mouse":true,"clicks":true,"scroll":true,"cursor":true,"clipboard":"names","ordered":true,"keyboardLayout":"com.apple.keylayout.Spanish-ISO","screens":[{"track":"screen","rect":[0,0,1512,982],"scale":2}]}
{"t":1532100,"type":"app","bundle":"com.apple.finder","name":"Finder"}
{"t":2010334,"type":"key","phase":"down","code":8,"key":"c","mods":["cmd"],"repeat":false}
{"t":2010334,"type":"clipboard","op":"copy","clip":1,"kinds":["files"],"fileCount":2,"files":[{"name":"demo.mov","ext":"mov"},{"name":"Clips","dir":true}]}
{"t":2190000,"type":"clipboard","op":"copy","clip":1,"kinds":["files"],"fileCount":2,"files":[…]}
{"t":2300000,"type":"key","phase":"down","code":5,"key":"g","chars":"g","mods":[],"repeat":false}
{"t":2400000,"type":"key","phase":"down","code":125,"key":"ArrowDown","mods":[],"repeat":false}
{"t":2600000,"type":"typing"}
{"t":3500000,"type":"mouse","phase":"down","button":"left","clicks":2,"mods":["cmd"],"pt":[812.5,433],"n":[0.5374,0.4409],"track":"screen"}
{"t":3501200,"type":"move","pt":[813,434],"n":[0.5377,0.442],"track":"screen"}
{"t":4100000,"type":"scroll","dx":0,"dy":-12,"pt":[813,434],"n":[0.5377,0.442],"track":"screen"}
{"t":5000000,"type":"canvas","track":"screen","rect":[100,80,1200,800]}
{"t":6400000,"type":"clipboard","op":"paste","clip":1,"kinds":["files"],"fileCount":2,"files":[…]}
{"t":7000000,"type":"clipboard","op":"change","clip":2,"kinds":["text"],"textChars":42,"textLines":1,"approx":true}
{"t":9000000,"type":"gap","reason":"secureInput","until":12000000}
```

| Campo | Significado |
| --- | --- |
| `t` | Microsegundos desde el epoch. **`t/1e6` es el segundo de `screen.mov`** |
| `type` | `key`, `typing`, `mods`, `mouse`, `move`, `scroll`, `app`, `canvas`, `clipboard`, `gap` |
| `phase` | `down` / `up` (teclas y botones) |
| `code`, `key` | Código virtual de macOS y nombre: especiales (`Return`, `ArrowDown`, `F5`…) o el carácter base de la tecla según el layout (`k` en ⌘K) |
| `chars` | Texto producido (sólo nivel `all`, sin ⌘/⌃) |
| `mods` | Subconjunto ordenado de `ctrl`, `opt`, `shift`, `cmd`, `fn`. En flechas, F-keys, inicio/fin, re/av pág y suprimir, `fn` sólo aparece si no lo añadió macOS por su cuenta (se omite siempre en esas teclas) |
| `repeat` | Autorepetición por mantener la tecla |
| `button`, `clicks` | `left`/`right`/`other`; 2 = doble clic, 3 = triple |
| `pt` | Puntos globales (origen arriba-izquierda de la pantalla principal) |
| `n`, `track` | Posición normalizada 0..1 dentro de la pantalla grabada `track`; ausentes si cayó fuera |
| `drag` | El cursor se movía con un botón presionado |
| `rect` | (`canvas`) Nueva posición global de una ventana grabada que se movió |
| `until`, `reason` | (`gap`) Fin del hueco y motivo: `secureInput`, `excludedApp`, `tapDisabled`; en Windows también `elevatedApp`, con una app de administrador al frente |

### Portapapeles (`type: "clipboard"`)

| Campo | Significado |
| --- | --- |
| `op` | `copy` (⌘C), `cut` (⌘X), `paste` (⌘V) o `change` (se copió sin atajo: menú, arrastre, otra herramienta) |
| `clip` | Identidad del contenido en la sesión. Copiar lo mismo otra vez conserva el id (triple ⌘C = mismo `clip` tres veces); un pegado lleva el id de lo que se pegó; contenido copiado antes de grabar recibe un id nuevo en su primer pegado |
| `kinds` | `files`, `text`, `url`, `image`, `other` (puede haber varios) |
| `files`, `fileCount` | Hasta 50 archivos con `name`, `ext` (minúsculas) y `dir: true` para carpetas; `fileCount` es el total |
| `textChars`, `textLines` | Tamaño del texto copiado |
| `preview` | Sólo nivel `preview`: una línea, saltos como ⏎, máx. 80 caracteres |
| `redacted` | `concealed` o `secretLike`: se omitieron detalles |
| `approx` | El tiempo es cuando Stalker notó el cambio (copias sin atajo), no el gesto |

`t` de `copy`/`cut`/`paste` es el instante de la tecla. Un ⌘C que no cambió
el pasteboard (nada seleccionado) no se registra. Pegar varias veces genera
un `paste` por vez, todos con el mismo `clip`.

## highlights.json

Derivado al detener con reglas simples (`HighlightDeriver` en `StalkerCore`).
Clipper puede ignorarlo y re-derivar desde `events.ndjson`. Mismos tiempos.

| Lista | Regla | Ejemplo |
| --- | --- | --- |
| `typingRuns` | Texto con pausas < 1.2 s; ⌫ borra; ⏎ cierra con `submitted: true` | `{"text":"git status","submitted":true}` |
| `shortcuts` | Tecla con ⌘ o ⌃ (sin autorepetición) | `{"combo":"⇧⌘P"}` |
| `keySequences` | ≥ 2 teclas de navegación con pausas < 0.8 s | `{"symbols":"↓ ↓ ↓ ⏎"}` |
| `clickBursts` | ≥ 3 clics a < 350 ms y en 24 pt | triple clic |
| `modifiedClicks` | Clic con modificador | `{"combo":"⌘+clic","n":[0.53,0.44]}` |
| `clipboard` | Una entrada por contenido copiado: `repeats` agrupa copias del mismo `clip` en < 3 s (sin pegados en medio); `pastes` lista cada pegado con su app. `op: "existing"` = se pegó algo copiado antes de grabar | `{"op":"copy","repeats":3,"files":[{"name":"demo.mov","ext":"mov"}],"pastes":[{"t":6400000,"app":"…"}]}` |
| `apps` | Rangos por app al frente | Finder 0:12–1:40 |
| `gaps` | Huecos sin registro y su motivo | Secure Input |

Regenerar: `stalker-session highlights <sesion> <salida.json>`.

## Recetas para Clipper

Con origen común, un evento en `t` µs ocurre en `t/1e6` s de la sesión. Las
escenas de grupo de Clipper usan tiempo master: proyectar con el placement de
la sesión en ese grupo y después los cortes, una sola vez.

| Señal | Efecto sugerido |
| --- | --- |
| `typingRuns` con `submitted` en terminal | Diálogo que teclea el comando al ritmo real (usar los `key` del log, no interpolar) |
| `shortcuts`, `keySequences`, teclas | Panel de teclas (`keys.caster`) |
| `clipboard` `copy`/`cut` con `files` | Tarjeta “Copiado: demo.mov + 1 carpeta” (icono por `ext`, carpeta por `dir`) |
| `clipboard` `paste` | Indicar qué se pegó (mismo `clip`) y hace cuánto se copió; repetir en cada pegado |
| `clipboard` con `repeats` > 1 | Mostrar una sola vez (opcional `×3`) |
| `clipboard` con `redacted` | Mostrar sólo el tipo (“texto oculto”), nunca inventar contenido |
| `modifiedClicks` ⌘+clic | Zoom al punto (`punch_in`) |
| `clickBursts` | Énfasis corto (`snap_in`) |
| `mouse` down | Onda en el punto (`cursor.ripple`) |
| `move` | Zoom que sigue al cursor, suavizado |
| `apps` | Capítulos y señales editoriales |
| `gaps` | No sugerir nada dentro ni cruzar texto a través |

Las coordenadas `n` son del cuadro original; transformarlas con el
crop/zoom/layout de Clipper y ocultar el efecto si el punto no está visible.

## Pendiente de validar en hardware

- Unidad de `CGEventGetTimestamp` en Apple Silicon (el código acepta ticks o
  nanosegundos y cae a “ahora”); medir desfase evento↔video (< 1 cuadro).
- Si clics/scroll/cursor funcionan sin el permiso de Monitoreo de entrada.
- Coordenadas de `SCStreamFrameInfo.screenRect` en modo ventana.
- Layouts no US (español, dead keys) en `key` y en la detección de ⌘C/⌘V.
- Portapapeles con apps que escriben el pasteboard tarde (> 1.2 s) o con
  formatos raros (copiar desde Photos, Figma, terminales con Secure Input).

## Adición compatible de 0.5.0

El evento `app` puede incluir `pid` (entero del proceso activado). Dos procesos
pueden compartir `bundle`; el PID ayuda a distinguirlos dentro de una sesión.
No identifica ventanas, puede reutilizarse después de terminar el proceso y no
cambia la identidad por bundle de `highlights.apps`. Un consumidor anterior lo
ignora. No se registra PID de apps excluidas.

## Ctrl+Fn mantenidos para zoom y seguimiento

Disponible como señal desde **0.5.0/build 7**, contrato 1.4 compatible.
[Fixture compartido](../Tests/Fixtures/modifier-hold/README.md).
Apple expone los modificadores mediante `flagsChanged`, en lugar de los
`keyDown`/`keyUp` de teclas normales ([referencia oficial](https://developer.apple.com/documentation/coregraphics/cgeventtype/flagschanged)).
El tap sigue siendo `listenOnly`: graba el gesto sin consumirlo ni hacer un
zoom de macOS en vivo.

Activar **teclado** (basta «Sólo atajos») y **cursor**. No hacen falta clics
ni guardar texto. El encabezado incluye `modifierTracking: "physical-fn/1"`
si el teclado quedó habilitado con permiso. Si se deniega, `keyboard: "off"`
y no hay capability. Los logs anteriores carecen de esta garantía.

```json
{"t":1000000,"type":"mods","key":"ctrl","code":59,"phase":"down","mods":["ctrl"],"pt":[400,300],"n":[0.4,0.3],"track":"screen"}
{"t":1100000,"type":"mods","key":"fn","code":63,"phase":"down","mods":["ctrl","fn"],"pt":[400,300],"n":[0.4,0.3],"track":"screen"}
{"t":1200000,"type":"move","pt":[450,320],"n":[0.45,0.32],"track":"screen"}
{"t":2000000,"type":"mods","key":"ctrl","code":59,"phase":"up","mods":["fn"],"pt":[450,320],"n":[0.45,0.32],"track":"screen"}
{"t":2100000,"type":"mods","key":"fn","code":63,"phase":"up","mods":[],"pt":[450,320],"n":[0.45,0.32],"track":"screen"}
```

`mods` en `type: "mods"` **sustituye todo el estado**. El gesto comienza a
1.1 s y termina a 2.0 s: deben estar ambas teclas abajo al mismo tiempo,
sin exigir que se presionen en el mismo instante. El orden no importa.
`phase`/`key`/`code` son opcionales: el snapshot manda. Ctrl de ambos lados
cuenta como un modificador; soltar una mientras la otra sigue abajo no es
una liberación agregada. `mods: []` es significativo y no se omite.
Fn se confirma sólo mediante su evento de código 63. Las flechas/F-keys no
arman el gesto por su flag implícito; tampoco usar `key.mods` para armarlo.

La posición del evento `mods` se añade **sólo si cursor está habilitado**;
`n`/`track` faltan cuando el puntero está fuera de las fuentes. Si no hay
ancla válida, Clipper debe esperar un `move` válido, sin inventar un centro.
La posición de `move` sigue siendo la señal de seguimiento; no necesita
modificadores repetidos en cada muestra. Puede quedar quieto todo el gesto.

### Interpretación que debe implementar Clipper

1. Opt-in por tipo/rango/app; exigir teclado+cursor y capability para Fn
   físico. Aceptar como aliases las combinaciones exactas `ctrl`+`fn` **o**
   `ctrl`+`opt`, configurables, para el mismo efecto. Una sola tecla nunca
   activa; `ctrl`+`opt`+`fn`, ⌘ o ⇧ adicionales tampoco. No usar un OR entre
   teclas sueltas: comparar el snapshot completo con uno de los dos conjuntos.
2. Crear un intervalo por cada combinación aceptada sostenida. Cambiar de
   alias cierra el anterior y abre otro; no unir intervalos a través de una
   liberación, aunque la pausa sea corta. Conservar `combo` para diagnóstico. Centro inicial:
   ancla del evento, después los `move` del mismo `track`. Suavizar el
   seguimiento, limitar el encuadre a bordes y transformar por crop/layout.
3. Cerrar al liberar cualquiera o añadir otro modificador, en `app`, en
   cualquier `gap` (incluso de duración cero), fin de sesión o fin de rango
   visible. No mantener el último estado a través de privacidad/tap caído.
   Los gaps se conocen al cerrar: procesarlos como intervalos antes de
   producir efectos. No interpolar posiciones dentro de ellos.
4. Si el cursor sale de la fuente, ocultar/suspender el seguimiento hasta
   tener posición válida. No saltar a otra pantalla silenciosamente.
   Un corte divide el intervalo: no arrastrar efectos sobre media eliminada.
   Proyectar una vez por placement de grupo, sync y cortes, igual que teclas.
5. Prioridad propuesta del gesto manual sobre zooms automáticos de rachas;
   no sumar dos zooms. Preview y export deben usar los mismos intervalos.

**Estado real:** Clipper `8063927` acepta estos campos en su lector compartido,
pero no interpreta `mods` como zoom sostenido. No se afirma que exista el
efecto, ni se escribe un highlight nuevo llamado «zoom». `highlights.json`
sigue siendo un resumen; el gesto se deriva del log crudo.

Ctrl+Fn es una elección cómoda si tu teclado expone Fn. En ciertos teclados
externos Fn se resuelve en firmware y macOS no recibe el código 63. En ese
caso no se puede reconstruir desde Stalker: alternativa configurable
**Ctrl+Option**, con el mismo protocolo de snapshots. Desde la revisión
del 29 de octubre se propone aceptar ambas como aliases, incluso si Fn funciona,
para que alternarlas tenga el mismo resultado. También revisar los
atajos del sistema/app que usas: Stalker no los bloquea. Fn mantenida antes
de iniciar o durante un gap no se presupone; soltar y volver a pulsar.

### Aceptación física pendiente

Grabar 15–20 s con teclado y cursor: Ctrl sola, Fn sola, ambas en ambos
órdenes, mover/parar mouse, soltar una; repetir con flechas/F-keys y cambiar
app. Comprobar que sólo ambos modificadores crean el intervalo y que no
cruza app/gaps. Probar en el teclado real (Fn/Globe y remapeos pueden variar).
Estas pruebas físicas y el render del futuro consumidor no se sustituyen
con eventos sintéticos. No se grabó contenido personal durante esta revisión.

### Rachas: productor y consumidor usan reglas distintas

`highlights.clickBursts` usa ≥3 presiones, huecos ≤350 ms y distancia de
24 pt respecto del primer clic. Desde build 7 cierra rachas, texto y secuencias
en cambios de app y gaps. No conoce la intención editorial de hacer zoom.
Clipper calcula rachas desde `events.ndjson` con huecos de hasta 1.2 s y sus
reglas de agrupación, gameplay y política por app. Es deliberadamente otra
heurística: el zoom de un gesto mantenido debe tener un modo independiente.


### Grabaciones reales revisadas · 2026-10-29

Se comprobaron dos capturas de 18.727 s y 22.185 s con eventos ordenados,
sin gaps y coordenadas de `screen` presentes en los seis gestos sostenidos.
La segunda confirma Fn de código 63, en ambos órdenes respecto de Ctrl,
alternando con Option. Esto valida la llegada física de Fn en este teclado;
no mide todavía el desfase evento↔frame ni valida el render del consumidor.
Se propone aceptar ambos aliases del mismo efecto, por opt-in. No cambia el
schema de captura ni obliga a reescribir sesiones/derivar nuevos highlights.
