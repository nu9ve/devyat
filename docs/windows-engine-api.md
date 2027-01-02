# El motor de devyat en Windows: módulos y métodos

Lo que `devyat-engine.exe` ofrece a `devyat.exe` y cómo se reparten los crates. Es el contrato interno de devyat en Windows: la interfaz y el motor se escriben por separado contra este documento. Si el código necesita algo distinto, se cambia aquí en el mismo commit.

**Regla:** la lógica vive en el motor. La interfaz presenta `state`, pide acciones y pone lo que sólo ella puede poner: el ícono del área de notificación, los atajos globales, las ventanas, los sonidos y los avisos.

## 1. Procesos

| Proceso | Qué hace |
| --- | --- |
| `devyat.exe` (C#, WinUI 3) | Una instancia por usuario. Ícono, atajos, panel, Configuración, overlays, sonidos y avisos. Arranca sin ventana. Es el padre del motor |
| `devyat-engine.exe serve --parent-pid <pid> --endpoint <archivo>` | Graba y guarda. Sirve `nu9ve-engine-v1` en un named pipe (`nu9ve_ipc::pipe::Server`, prefijo `devyat-engine`), escribe `{"pipe":…,"pid":…,"process_start_us":…}` en `<archivo>` y se registra en `engines\devyat.json`. Si el padre muere, detiene y guarda la grabación, y sale. Al salir, lo primero es la grabación, la nota, los ajustes y la señal; apagar el controlador y soltar el look van después, a la vez y con 1 s entre los dos: un controlador que no contesta no retrasa el apagado de Windows |
| `devyat-engine.exe <orden>` | La CLI: `record`, `info`, `inspect`, `voice`, `backup`, `highlights`, `retitle`, `archived`, `notes …`, y `serve` sin argumentos, por líneas en la entrada y salida estándar (registro §10.3) |

Un marco por conexión, 1 MiB como máximo. `state` puede esperar hasta 20 s dentro del motor, así que el servidor usa `max_clients: 16` y un `stop_wait` corto.

**La señal de grabación** (`recording\devyat.json`, `nu9ve-recording-v1`) la comparten la app y `devyat-engine record`: en reposo no hay archivo, que el contrato lee como `idle`. La publica quien graba, y la retira al guardar. Nadie pisa la de otro proceso vivo; una que dejó un proceso muerto se reemplaza. Si la app y la consola graban a la vez, se anuncia la primera, y la segunda toma el archivo en su siguiente cambio de fase cuando queda libre.

## 2. Carpetas

| Qué | Normal | Con `DEVYAT_QA_ROOT` (absoluta) |
| --- | --- | --- |
| Datos de devyat: `presets.json`, `library.json`, `scenes.json`, `settings.json`, `agent-changes.ndjson`, `retitle\` | `%LOCALAPPDATA%\devyat\` | `<raíz>\AppData\Local\devyat\` |
| Biblioteca por omisión | `<carpeta Videos conocida>\devyat` | `<raíz>\Videos\devyat` |
| Lo de la suite: `engines`, `installed`, `recording`, `items`, `controllers`, `lights`, `agent` | `%LOCALAPPDATA%\nu9ve\…` | `<raíz>\AppData\Local\nu9ve\…`, salvo la variable `NU9VE_*_DIR` de cada contrato |

`devyat_suite::paths::Paths` es la única fuente de estas rutas en Rust, y `Devyat.Core.DevyatPaths` en C#.

## 3. Crates de `engine/`

| Crate | Qué tiene | Depende de |
| --- | --- | --- |
| `devyat-session` | Manifest, layout, nombres, cierre, recuperación; `library` (`presets.json`, `library.json`, espacio) y las reglas de cada preset. `json` es el único escritor de JSON «como Swift» (`pretty`, `line`, `struct_line`): los demás crates usan ése | core |
| `devyat-events` | `events.ndjson` y `highlights.json`: tipos, privacidad, modificadores, orden y derivación. Sin Windows | `devyat-session` |
| `devyat-scene` | `scene.ndjson`, `midi.ndjson`, geometría del recuadro de la cámara, `scenes.json` y su estado. Sin Windows | `devyat-session` |
| `devyat-voice` | Procesador, limitador, analizador, medidor, actividad, WAV (con RF64) y recorte de notas. Sin Windows | `devyat-session` |
| `devyat-capture` | Sólo Windows: reloj QPC, pantallas y ventanas, vista previa, video, audio, entrada, y el grabador que los junta | los cuatro anteriores |
| `devyat-suite` | Rutas, señal de grabación, catálogo de acciones, notas, etiquetas, samples, luces, controlador, nüün, `installed` | core, `devyat-session`, `devyat-scene`, `devyat-voice` |
| `devyat-stage` | Sólo Windows: la escena en vivo, con la cámara y el compositor en Direct3D 11 | `devyat-scene` |
| `devyat-engine` | El binario: la máquina de estados de la app, los métodos, el pipe y la CLI | todos |

Tiempos: el reloj de sesión es QPC en unidades de 100 ns (`MediaTime { timescale: 10_000_000 }`, `clock: "qpc"`). El `t` de `events`, `scene` y `midi` son µs desde el epoch.

### 3.1 El grabador (`devyat_capture::recorder`)

Es lo único que el motor usa para grabar. Todo lo de `CaptureEngine.swift` y `SessionFinalizer.swift` vive detrás; la máquina de estados (cuenta atrás, espacio, fases, señal, sonidos) es de `devyat-engine`.

```rust
pub struct RecorderOptions {
    pub preset: RecordingPreset,
    pub library: PathBuf,                  // carpeta de sesiones, ya comprobada
    pub session_id: Uuid,                  // el que ya dijo la señal al preparar
    pub project: Option<SessionProject>,
    pub app_version: String,
    pub own_hotkeys: Vec<devyat_events::HotKey>,
}
pub enum RecorderEvent {
    MicrophoneReceived,
    SystemAudioReceived,
    Issue(String),                         // aviso nuevo, para `recording.issues`; no detiene nada
    Failed(Error),                         // la grabación ya no puede seguir: el motor llama a `stop`
}
pub type OnEvent = Arc<dyn Fn(RecorderEvent) + Send + Sync>;  // nunca bloquea

impl Recorder {                            // Send + Sync; el motor lo guarda en un Arc
    pub fn start(options: RecorderOptions, on_event: OnEvent) -> Result<Self>;   // vuelve ya grabando
    pub fn session_id(&self) -> Uuid;
    pub fn folder(&self) -> &Path;         // `….recording.devyat`, o como lo nombre `devyat-session`
    pub fn epoch(&self) -> Epoch;
    pub fn created_at(&self) -> Timestamp;
    pub fn screen(&self) -> RecordedScreen;            // display_id, bounds en píxeles y escala de la primera pista
    pub fn captures(&self) -> &[&'static str];         // para la señal: screen, system_audio, microphone
    pub fn issues(&self) -> Vec<String>;
    pub fn take_levels(&self) -> RecorderLevels;       // microphone_db y system_db, Option<f64>
    pub fn append_scene(&self, event: SceneEvent) -> Result<()>;
    pub fn record_midi(&self, message: MidiMessage, ticks: i64, device: &str, profile: Option<&str>) -> Result<()>;
    pub fn start_note(&self, folder: &Path, on_voice: NoteVoice) -> Result<NoteTaker>;  // el micrófono de la sesión
    pub fn set_project(&self, project: Option<SessionProject>) -> Result<()>;   // hasta `stop`
    pub fn stop(&self, trim: Option<PixelRect>) -> Result<FinishedSession>;     // una vez; bloquea hasta cerrar
}
pub struct FinishedSession { pub folder: PathBuf, pub manifest: SessionManifest, pub problem: Option<String> }
```

`stop` siempre guarda lo que haya: `Err` sólo si no quedó ni la carpeta. `devyat_capture::decode` tiene `probe(path)` y `decode(path, start_s, duration_s)` por Media Foundation, para los samples.

## 4. Archivos de una sesión en Windows (`devyat-clipper` 1.8)

| Archivo | Formato |
| --- | --- |
| `screen.mp4`, `screen-N.mp4` | MP4 fragmentado: H.264 o HEVC por hardware, y en `screen.mp4` el audio de la computadora en AAC, escrito en vivo |
| `sources/system.wav`, `sources/mic.wav` (`-N` por segmento) | PCM sin procesar, con su muestra 0 en el epoch. Los huecos van con silencio y en `gaps`. RF64 al pasar de 4 GB. La cabecera se actualiza cada segundo, así un corte deja un archivo legible |
| `mic.wav` | La voz, igual que en la Mac; RF64 al pasar de 4 GB, en vez de CAF |
| `events.ndjson`, `highlights.json`, `scene.ndjson`, `midi.ndjson`, `manifest.json` | Los mismos |

El nombre real de cada archivo es `tracks[].relativePath`.

## 5. Métodos

Los parámetros y las respuestas van en `snake_case`. Un preset viaja con las claves de `presets.json` (`camelCase`), tal cual. Un error lleva `code` y un `message` en español para la persona.

### 5.1 Estado

| Método | Parámetros | Respuesta |
| --- | --- | --- |
| `engine_info` | — | El de `nu9ve-engine-v1` |
| `state` | `since` (revisión, 0 = ya), `wait_ms` (≤ 20000) | El estado entero (abajo) en cuanto `revision > since`, o `{"revision": n, "unchanged": true}` |
| `levels` | — | `{"microphone_db", "system_db", "note_db", "monitor": {"microphone_db", "system_db"}}`, o `null` en lo que no corre. Se pide a ≤ 15 Hz y sólo con un medidor a la vista |
| `quit` | — | Detiene y guarda lo que haya, y sale |

```json
{
  "revision": 41,
  "recording": {
    "phase": "idle|countdown|preparing|recording|stopping", "countdown": 0, "elapsed_s": 0.0, "epoch_us": null,
    "session_id": null, "session_path": null, "markers": 0, "issues": [], "confirming_low_space": false,
    "screen": {"display_id": "…", "x": 0, "y": 0, "width": 1920, "height": 1080, "scale": 1.0},
    "microphone_received": false, "system_audio_received": false, "wants_quiet": false, "hears_devyat": false
  },
  "library": {
    "presets": [], "selected_preset_id": "…", "output_directory": "…", "output_display": "~\\Videos\\devyat",
    "reveal_after_recording": false, "available": true, "problem": null,
    "space": {"available_bytes": 0, "estimated_minutes": 0, "is_low": false}
  },
  "project": {"name": "", "country": "", "preview": null, "last": null, "suggestions": []},
  "last_session": {"path": "…", "completed": true, "project": null, "can_retitle": false, "summary": null},
  "unfinished": ["…"],
  "message": {"error": null, "obstacle": null, "notice": null},
  "monitor": {"running": false, "listening": false, "notes": [], "testing": false, "test_result": null, "suggested_gain_db": null},
  "notes": {
    "phase": "idle|capturing|saving", "id": null, "mode": "toggle|hold", "started_ms_ago": null, "live_text": "",
    "problem": null, "flash": null, "status": null, "input_name": null, "language": "es", "language_origin": "de la suite", "language_is_own": false,
    "language_problems": [], "transcription": "after_saving|unavailable", "list_changes": 0,
    "speech": {"state": "no_agent|old_agent|failed|unsupported|missing|installing|ready", "model": null, "installing": null, "done": 0, "total": null, "problem": null,
               "models": [{"id": "…", "title": "…", "download_bytes": 574041195, "default": true, "installed": false}]}
  },
  "scene": {"id": "…", "scenes": [{"id": "…", "name": "…"}], "window_open": false, "pip": null, "corner": "bottomRight", "camera_on": false, "mirror": null, "can_edit": true, "problems": []},
  "controller": {"enabled": false, "mode": "off|direct|agent|waiting", "port": null, "profile": null, "learning": null, "problem": null, "lights": {}},
  "lights": {"available": false, "on_air_look": null, "problem": null, "pairing": null},
  "settings": {},
  "events": [{"seq": 7, "type": "sound|saved|open|flash", "…": "…"}]
}
```

`events` son los últimos 32 sucesos de un solo uso, con `seq` creciente: la interfaz hace los que no ha visto y, al conectarse, salta los anteriores.

- `sound`: `cue` = `recording_starts`, `countdown_cancelled`, `recording_saved`, `recording_failed`, `marker`. Los demás son de la interfaz, que mira `recording.wants_quiet` (la suite graba, desde la cuenta atrás: manda `sounds_while_recording`) y `recording.hears_devyat` (sonaría dentro del video).
- `saved`: `path`, `failed`, `detail`, `reveal`.
- `open`: `page` (de Configuración).

Mientras graba con `systemAudioScope` en «todo menos una app», Windows no deja excluir también a devyat: el motor no manda `sound` hasta detener.

`settings` es lo que la persona elige y no cabe en un preset (`settings.json`), con estas claves y omisiones: `overlay` (`camera|clock|none` = `camera`), `camera_guide` (el estado de `CameraGuide`), `notes_bubble` (true), `notes_blur` (true), `notes_live_background` (true), `notes_bubble_in_video` (true), `notes_sweep_in_video` (true), `notes_trim` (true), `notes_topics` ([]), `agents_notes_text` (false), `sounds_while_recording` (`keep_playing|quiet_interface|quiet_all`; `quiet` se lee como `quiet_all`), `on_air_look` (null), `default_camera` (null). Las dos `notes_…_in_video` valen lo que diga `notes_in_video`, la única que había antes, mientras no se elija cada una.

### 5.2 Grabar

| Método | Parámetros | Qué hace |
| --- | --- | --- |
| `recording_start` | `low_space_confirmed` | Con poco espacio y sin confirmar da `low_space` con `available_bytes` y `estimated_minutes`; la interfaz pregunta. Con cuenta atrás pasa por `countdown` |
| `recording_cancel_countdown` | — | |
| `recording_stop` | `trim`: `{x, y, width, height}` o ausente | `trim` es el ícono, para no registrar el clic que detiene |
| `recording_toggle` | `source`: `keyboard`, `menu`, `panel` | Lo que toque según la fase |
| `marker_add` | `source`, `control` | Una línea `marker` en `scene.ndjson` |
| `camera_guide_set` | `guide` (estado completo), `settled_ms_ago` | Una línea `pip_layout`; se guarda en `settings.camera_guide` |
| `preview` | — | `{"jpeg_base64", "width", "height", "highlight": [x, y, w, h] o null}` de lo que grabará el preset |

### 5.3 Biblioteca, presets y fuentes

`preset_update {preset}`, `preset_select {id}`, `preset_duplicate`, `preset_remove`, `library_set_output {path}`, `library_reset_presets` (con respaldo del archivo), `project_set {name, country}`, `settings_set {key, value}`, `message_dismiss {which}`, `recovery_refresh`.

`sources {mode}` da `{"sources": [{"id", "label", "display_id", "app_id", "window_title"}], "displays": [{"id", "label", "display_id", "screen"}], "microphones": [{"id", "name", "input_channels", "sample_rate"}], "apps": [{"id", "name"}]}`.

- **`display_id`** es la ruta estable del monitor (`DISPLAYCONFIG_TARGET_DEVICE_NAME.monitorDevicePath`), no `\\.\DISPLAY1`, que cambia. Va en `displayUUID` del preset.
- **`screen`**, en cada pantalla, es `{"display_id", "x", "y", "width", "height", "scale"}`: su lugar en el escritorio en píxeles físicos y su escala, como en `recording.screen`. Qué id tiene cada pantalla es regla del motor: los overlays y el selector de región la encuentran por su lugar, y sólo calculan el id por su cuenta si el motor no contesta en 1 s. En una ventana es `null`.
- **`app_id`** es el AppUserModelID si lo hay y, si no, el nombre del ejecutable en minúsculas (`chrome.exe`). Va en `windowApplicationBundleID`, `systemAudioBundleIDs` y `excludedBundleIDs`.

`monitor_start`, `monitor_stop`, `monitor_listen {on}`, `audio_test` (3 s; el resultado llega por `state.monitor`).

### 5.4 Notas y samples

`note_toggle {trigger}`, `note_hold_begin {trigger}`, `note_hold_end`, `note_stop`, `note_dismiss_problem`, `note_use_input {id}`, `notes_recent {limit}`, `note_delete {id}`, `notes_classify`, `notes_vocabulary`, `notes_language_set {value}` (sin valor vuelve al heredado), `speech_look`, `speech_install {model}`, `speech_install_cancel`, `agent_changes_recent`, `agent_change_undo {id}`. Por MCP (`mcp_tools`, `mcp_call`): `note_list`, `note_get`, `note_create`, `agent_changes` y `agent_undo`, con la privacidad de [MCP](mcp.md).

`samples_list`, `sample_add {path, cut_start_s, cut_duration_s}` (sin corte y con más de 30 s da `needs_cut` con `duration_s`), `sample_update {id, name, mode, gain_db, color}`, `sample_remove {id}`. Reproducirlos es de la interfaz.

### 5.5 Escena, controlador y luces

`scene_select {id}`, `scene_pip_toggle`, `scene_pip_corner_next`, `scene_window {open}`, `scene_cameras`, `scene_camera_set {id}`, `scene_layer_edit {mask, feather, shadow, size, mirror}`, `scene_preview` (un JPEG de ≤ 640 px, a ≤ 15 Hz con la página a la vista), `scene_reload`.

`controller_set_enabled {on}`, `controller_ports`, `controller_use {port}`, `controller_mappings`, `controller_learn {action, argument}`, `controller_learn_confirm`, `controller_learn_cancel`, `controller_remove {action, argument}`, `controller_restore_factory`, `controller_test_lights`, `controller_focus`, `action_run {action, argument, source, control, value}`, `actions_catalog`.

`lights_view`, `lights_run {action, argument}`, `lights_pair {bridge}`, `lights_pair_cancel`, `lights_library_read {layer}`, `lights_library_write {layer, library}`.

### 5.6 nüün y el agente

`nuun_status`, `nuun_choose_engine {path}`, `projects_refresh`, `archive_review {folder}`, `retitle_last {name, country}`.

La cuenta y la oferta del agente son del core en C# (`SuiteAccountStore`, `AgentOffer`) y no pasan por este motor.

### 5.7 Precisiones

Completa lo anterior; no cambia nada de lo que dice.

- **Respuestas.** Lo que sólo es una orden contesta en cuanto se acepta, con `{"revision": n}`; cómo termina se ve en `state`. Un parámetro que el método no conoce se ignora.
- **`state`.** Un `since` que este motor todavía no tiene (el de otro proceso) contesta ya, como 0. Al cerrar, las esperas se sueltan.
- **Nulos.** `last_session` es `null` si no hay ninguna; `library.space`, hasta la primera medida o con el disco desconectado; `recording.screen`, `epoch_us`, `session_id` y `session_path`, fuera de una grabación. `epoch_us` son µs desde 1970 (precisión de ms). `sample_rate` e `input_channels` son 0 si Windows no los dice.
- **Proyectos.** `project.last` y `last_session.project` son `{"name", "country"}`. El de la sesión es el que esté escrito al detener, como en la Mac: se puede escribir mientras graba. Sin país se guarda sin proyecto, y `message.notice` lo dice. La siguiente empieza sin proyecto.
- **La sesión guardada.** `last_session.summary` es `{"seconds", "files": [{"kind", "title", "name"}], "warnings": [texto], "failure": texto o null}`, de la que se acaba de grabar; `null` en la que se leyó al abrir. Dice lo que hay en cada archivo, así que `message.notice` ya no lo repite.
- **Lo que impide grabar.** `message.obstacle` es el código de `message.error` cuando la persona lo puede arreglar: `source_missing` (el preset graba una ventana y no hay ninguna elegida), `microphone_missing` (el elegido no está conectado y hay otros), `microphone_blocked` o `no_microphone`. Se comprueba antes de la cuenta atrás. Se va con el error, o al cambiar el preset.
- **Con poco espacio,** `available_bytes` y `estimated_minutes` van dentro de `error`, junto a `code` y `message`.
- **`recording_toggle`** nunca falla por la fase ni por el espacio: lo que impide grabar va en `message`, y con poco espacio un segundo toque antes de 4 s graba (`confirming_low_space`, y `confirming_source` con quién lo pidió).
- **`recording_stop`** en la cuenta atrás la cancela; mientras abre o cierra no hace nada; en reposo da `not_recording`, igual que `marker_add` fuera de `recording`.
- **`camera_guide_set`.** La interfaz lo manda una vez al entrar en `recording` y después con cada cambio asentado. La primera línea de la sesión lleva `source: recording` y las demás `overlay`; una guía igual a la anterior no se escribe.
- **Durante una grabación** dan `busy` `preview`, los `preset_*` y `library_set_output`. Los medidores se cierran solos y vuelven al terminar. `project_set` y `settings_set` siguen.
- **`library_set_reveal {on}`** cambia `reveal_after_recording`.
- **`hotkeys_set {keys: [{code, mods}]}`** dice los atajos globales que tiene la interfaz, para que no queden en `events.ndjson`: `code` es la tecla virtual y `mods` usa `ctrl`, `shift`, `opt`, `cmd`. Sin llamarlo son Ctrl+Mayús+9 y Ctrl+Mayús+8.
- **`serve --app-version <versión>`** (opcional) es la versión de la app en los manifests, la señal y el registro; sin él, la del motor. **`--hidden true`** (opcional) dice que la app abrió sin ventana, para una acción de la página de la suite: hasta el primer `controller_focus` no toma la página del controlador.
- **Escena.** `scene.ndjson` anota sólo los cambios hechos mientras se graba, como en la Mac: la escena del principio no lleva línea.
- **Códigos propios:** `invalid_params`, `unknown_method`, `not_available`, `busy`, `closing`, `not_recording`, `not_running` (medidores apagados), `low_space`, `presets_unreadable`, `not_found`, `source_missing`, `microphone_missing`, `last_preset`, `folder_unavailable`, `internal_error`. Los demás son los del crate que falla (`invalid_preset`, `invalid_project`, `volume_unavailable`, `unknown_setting`, `invalid_setting`…).

### 5.8 Formas de notas, controlador, luces, escena y nüün

Lo que §5.4 a §5.6 dejaban sin forma. Un campo que falta es `null`.

**Notas**
- `state.notes` añade `trigger` (`hotkey|menu|midi`), `problem_kind` (`no_device|missing_chosen|silent|quiet`, junto al texto de `problem`), `discarded` (`too_short|no_signal|no_voice`, hasta la siguiente nota) e `inputs` (`[{"id", "name"}]`, sólo con problema de micrófono). `flash` es el texto corto de la burbuja y se borra solo a los 4 s; `status`, la frase larga.
- **Una nota que sigue al detener la grabación:** toma el micrófono de la sesión (`input_name` es `null`). Al detener, la sesión se sella en ese instante (`Session::seal`) y, antes de soltar el micrófono, la nota abre el del preset (`NoteMicrophone::take_over`): se unen por la hora de cada muestra, sin hueco ni voz repetida, y un micrófono con otra frecuencia pasa a la de la nota. Si a los 2 s no se encontraron, lo que falte queda en silencio. `input_name` dice entonces el nuevo; `inputs` va vacío y `note_use_input` responde `busy`, porque cambiar de entrada empieza otra nota. Si no se puede abrir, la nota se guarda ahí y `status` dice por qué. Con el motor cerrándose, la nota termina con la grabación. Mientras una nota siga, `recording_saved` no suena: su micrófono lo oiría.
- `notes_recent` → `{"notes": [{"id", "created_at", "seconds", "text", "topic", "topic_title", "project", "path", "bundle", "has_audio", "origin", "session", "transcribing", "transcribed", "can_delete", "language", "typed", "by_assistant", "tags"}]}`. `notes_classify` → `{"classified": n}`. `notes_vocabulary` → `{"apps": [nombre]}`, las apps instaladas de la suite que se reconocen en una nota.
- **Notas de otros:** `notes_recent` suma, por fecha, las notas móviles de Navi y las que el agente trajo de otros dispositivos (`_remote`). Su `id` es `<app>/<id>`, `origin` dice de dónde vienen («Navi · iPhone»; `null` en las de este devyat) y `can_delete` es `false`: sólo se muestran. Recuperar, borrar, clasificar, transcribir, deshacer y MCP no las ven. El motor vigila `items\navi`, `items\_remote` y `agent\notices` y sube `list_changes` cuando cambian. Los archivos de una réplica tienen la ruta del otro equipo, así que aquí no tienen audio.
- **Voz a texto** (`nu9ve-speech-v1`): el agente de la suite pasa cada nota a texto después de guardarla, de una en una, la más nueva primero y nunca mientras se graba; también las que se quedaron sin texto antes de tener modelo. Con su texto se clasifica. `transcription` es `after_saving` si hay con qué, y `transcribed` dice que la nota ya se oyó: sin `text`, no había palabras. `speech.models` trae lo que falta por bajar de cada modelo, con el programa que lo corre (`download_bytes`). Sólo `speech_install` baja algo, y sólo lo pide un botón que dice cuánto pesa. `speech_look` vuelve a mirar el agente.
- `agent_changes_recent` → `{"changes": [{"id", "at", "client", "tool", "summary", "can_undo", "undone"}]}`.

**Samples**
- `samples_list` → `{"samples": [{"id", "name", "file", "path", "seconds", "mode": "one_shot|loop|hold", "gain_db", "color", "missing", "channels", "sample_rate", "cut"}], "folder"}`. `cut` es `null` o el tramo que se guardó de un archivo largo, `{"file", "start_s", "duration_s"}`. Entran WAV, AIFF, CAF y lo que Media Foundation lea (M4A, MP3); AIFF, CAF y los cortes se guardan en WAV. `sample_add` contesta `{"sample": {…}, "duplicate"}`; `duplicate` dice que ya estaba.

**Controlador**
- `mode` dice quién tiene el aparato: `agent`, el agente de la suite; `waiting`, el agente se fue y puede volver en un momento; `direct`, devyat. Con el agente, `port`, `profile` y `sources` son los suyos, y `controller_test_lights` da `not_found`. `suite_linked` dice que la página de la suite manda acciones a devyat, también con «Controles» apagado.
- `controller_learn` en modo `agent` pide el aparato prestado, porque WinMM lo da a un solo programa: devyat se despide del agente, lo abre sin pintarlo y lo devuelve al asignar, al cancelar o a los 15 s. Si otra app lo sigue usando por el agente, da `busy`.
- `controller_focus` dice que una ventana de devyat pasó al frente, y la página del controlador la sigue.
- `state.controller` añade `suite_linked`, `has_page` (en modo `agent`), `has_feedback`, `last_message`, `can_learn` y `sources` (nombres). `profile` es `{"id", "name", "vendor", "layout": [columnas, filas] o null, "controls": [{"id", "label", "kind": "note|cc|pitch", "grid": [columna, fila] o null}]}`. `lights` es `{"<control>": {"color": "red|orange|yellow|green|cyan|blue|purple|pink|white" o null, "motion": "solid|blink|pulse", "dim"}}`.
- `learning` es `null` o `{"step": "baseline|listening|found", "action", "argument", "title", "label", "displaces", "expires_ms"}`; `label` y `displaces` sólo en `found`.
- `controller_ports` → `{"ports": [nombre], "current"}`. `controller_mappings` → `{"mappings": [{"action", "argument", "label", "control"}]}`.
- `actions_catalog` → `{"groups": [{"title", "rows": [{"action", "argument", "title", "keys", "state": "off|available|active|warning", "state_title", "mapping": texto o null}]}]}`. Lo que cambia solo (estado, luces) hace subir `revision`; la página lo vuelve a pedir.

**Luces**
- `state.lights.available` dice si un agente sirve luces; `pairing` es `null` o `{"bridge", "message"}`; `revision` crece cuando cambia lo que da `lights_view`.
- `lights_view` → `{"bridges": [{"id", "name", "model", "state"}], "protocols": [{"name", "error"}], "local_network_refused", "looks": [{"id", "title", "color", "origin": "scene|suite|app", "layer", "favorite", "active"}], "missing": [texto], "targets": [{"id", "name", "detail", "kind": "group|fixture", "on", "brightness", "color", "reachable"}]}`. Los colores van como `#rrggbb`.
- `lights_look_save {title, suite}`, `lights_look_remove {id}` y `lights_look_favorite {id}` hacen las ediciones de la página; `lights_library_read` y `lights_library_write` quedan para el documento entero (`{"library", "problem"}`).
- `lights_run` y `action_run` aceptan `select_look` con `id`, `id/fast`, `id/slow` o `id/cut`.

**Escena**
- `state.scene.pip` es `null` si la escena no tiene recuadro y, si lo tiene, `true` o `false`. `camera` es `{"id", "name", "missing"}` o `null`; `layer` es `{"mask": "circle|rounded|rectangle", "radius", "feather", "shadow", "size", "mirror"}` o `null`; `radius` sólo cuenta con `rounded`, y `scene_layer_edit` también lo acepta. Cada elemento de `scenes` añade `summary`, sus capas en una línea, como en la Mac. `mirror` dice si la cámara se ve como en un espejo, con recuadro o sin él, y es `null` si ninguna escena tiene cámara; `can_edit` es `false` mientras `scenes.json` no se pueda leer: no se escribe encima.
- `scene_camera_set` elige la cámara por omisión (`settings.default_camera`): es el mismo valor. Lo que se cambia con los métodos `scene_*` va a `scene.ndjson` con origen `panel`; desde un control, con el del control.
- `scene_cameras` → `{"cameras": [{"id", "name"}], "selected", "access": "allowed|denied|unknown"}`. `scene_preview` responde como `preview`, sin `highlight`; con la cámara apagada la enciende mientras se siga pidiendo y la suelta a los 3 s.
- `scene_open_file` y `scene_open_backgrounds` contestan `{"path"}` para que la interfaz lo abra; crean lo que falte.

**nüün**
- `nuun_status` → `{"state": "ready|not_found|incompatible|failed", "engine": ruta o null, "chosen", "version", "message", "can_retitle", "archive_folder"}`.
- `archive_review {folder}` → `{"candidates": [{"path", "name", "session_id", "created_at", "seconds", "project", "bytes"}], "bytes"}`. devyat sólo las muestra: liberarlas es de nüün, que revisa qué usa Clipper.
- `retitle_last` → `{"path"}` y actualiza `last_session`.
