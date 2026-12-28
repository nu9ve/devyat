//! What Stalker does from a menu, a shortcut or a controller (nu9ve-commands-v1 §1), and the state each command
//! shows on a controller, after `StalkerActions.swift`. The controller itself and its maps are in
//! [`crate::controller`].
//!
//! No command has `run` or `mcp`: the catalog says what exists, and the app's `action_run` runs it. A
//! controller may invoke every command offered: all are triggers.

use crate::lights::{self, LookArgument, Snapshot, StepArgument};
use crate::notes::NoteMode;
use nu9ve_commands::{Argument, Catalog, Command, Kind, Level};
pub use nu9ve_midi::ActionState;
use nu9ve_midi::{Color, Light, Motion, Rgb};
use stalker_session::Uuid;
use std::sync::Arc;

/// What a command's argument names, when it takes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgumentKind {
    /// The preset's UUID.
    Preset,
    /// The scene's id.
    Scene,
    /// `toggle` or `hold` ([`NoteMode`]).
    NoteMode,
    /// A look of the suite's lights: `relax` or `relax/slow`.
    Look,
    LightTarget,
    LightStep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    /// Never changes nor is reused: maps, scene events and flows name it.
    pub id: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    pub level: Level,
    /// What fits on a keycap or a pad label.
    pub short: &'static str,
    /// The factory shortcut, only to show. The app's window registers it, also as the person changed it.
    pub keys: Option<&'static str>,
    pub argument: Option<ArgumentKind>,
    /// Surface §4: the agent sends 1 on press and 0 on release (hold to talk).
    pub momentary: bool,
}

/// The Mac's ⌘⇧9, ⌘⇧0 and ⌘⇧8. None of Stalker's shortcuts uses Fn, which Windows does not give to apps.
const RECORD_KEYS: &str = if cfg!(windows) {
    "Ctrl+Mayús+9"
} else {
    "⌘⇧9"
};
const SCENE_KEYS: &str = if cfg!(windows) {
    "Ctrl+Mayús+0"
} else {
    "⌘⇧0"
};
const NOTE_KEYS: &str = if cfg!(windows) {
    "Ctrl+Mayús+8"
} else {
    "⌘⇧8"
};

const LIGHTS: &str = "Luces";

const fn action(
    id: &'static str,
    title: &'static str,
    group: &'static str,
    level: Level,
    short: &'static str,
) -> Action {
    Action {
        id,
        title,
        group,
        level,
        short,
        keys: None,
        argument: None,
        momentary: false,
    }
}

impl Action {
    const fn keys(self, keys: &'static str) -> Self {
        Self {
            keys: Some(keys),
            ..self
        }
    }

    const fn takes(self, argument: ArgumentKind) -> Self {
        Self {
            argument: Some(argument),
            ..self
        }
    }

    const fn momentary(self) -> Self {
        Self {
            momentary: true,
            ..self
        }
    }
}

/// Starting a capture is work outside the app (screen, microphone, files): `act`, not irreversible.
pub const TOGGLE_RECORDING: Action = action(
    "recording.toggle",
    "Grabar o detener",
    "Grabación",
    Level::Act,
    "Grabar",
)
.keys(RECORD_KEYS);
/// A marker is written into the session and Stalker has no undo for it.
pub const MARKER: Action = action(
    "recording.marker",
    "Marcador",
    "Grabación",
    Level::Act,
    "Marca",
);
pub const SELECT_PRESET: Action = action(
    "preset.select",
    "Elegir preset",
    "Presets",
    Level::Edit,
    "Preset",
)
.takes(ArgumentKind::Preset);
pub const NEXT_PRESET: Action = action(
    "preset.next",
    "Preset siguiente",
    "Presets",
    Level::Edit,
    "→",
);
pub const PREVIOUS_PRESET: Action = action(
    "preset.previous",
    "Preset anterior",
    "Presets",
    Level::Edit,
    "←",
);
/// Showing a scene is `show`: nothing is written outside the session's own log.
pub const SCENE_WINDOW: Action = action(
    "scene.window.toggle",
    "Ventana de escena",
    "Escena",
    Level::Show,
    "Escena",
)
.keys(SCENE_KEYS);
pub const SELECT_SCENE: Action =
    action("scene.select", "Escena", "Escena", Level::Show, "Escena").takes(ArgumentKind::Scene);
pub const TOGGLE_PIP: Action = action(
    "scene.pip.toggle",
    "Mostrar u ocultar PiP",
    "Escena",
    Level::Show,
    "PiP",
);
pub const NEXT_PIP_CORNER: Action = action(
    "scene.pip.corner.next",
    "PiP a la esquina siguiente",
    "Escena",
    Level::Show,
    "Esquina",
);
/// It records the microphone and writes an item. One command in two forms, its argument ([`NoteMode`]).
pub const CAPTURE_NOTE: Action =
    action("notes.capture", "Nota de voz", "Notas", Level::Act, "Nota")
        .keys(NOTE_KEYS)
        .takes(ArgumentKind::NoteMode)
        .momentary();
/// The suite's lights, through the agent. They change the room.
pub const SELECT_LOOK: Action = action(
    "lights.look.select",
    "Poner un look",
    LIGHTS,
    Level::Act,
    "Look",
)
.takes(ArgumentKind::Look);
pub const TOGGLE_LIGHTS: Action = action(
    "lights.toggle",
    "Prender o apagar",
    LIGHTS,
    Level::Act,
    "Luz",
)
.takes(ArgumentKind::LightTarget);
pub const LIGHTS_BRIGHTNESS: Action = action(
    "lights.brightness",
    "Brillo por pasos",
    LIGHTS,
    Level::Act,
    "Brillo",
)
.takes(ArgumentKind::LightStep);

/// Every action, in the order Settings shows it.
pub const CATALOG: [Action; 13] = [
    TOGGLE_RECORDING,
    MARKER,
    SELECT_PRESET,
    NEXT_PRESET,
    PREVIOUS_PRESET,
    SCENE_WINDOW,
    SELECT_SCENE,
    TOGGLE_PIP,
    NEXT_PIP_CORNER,
    CAPTURE_NOTE,
    SELECT_LOOK,
    TOGGLE_LIGHTS,
    LIGHTS_BRIGHTNESS,
];

pub fn find(id: &str) -> Option<&'static Action> {
    CATALOG.iter().find(|action| action.id == id)
}

/// What is offered now: the lights actions only while the agent serves lights (nu9ve-lights-v1 §8).
pub fn offered(lights: bool) -> impl Iterator<Item = &'static Action> {
    CATALOG
        .iter()
        .filter(move |action| lights || !action.is_lights())
}

/// The arguments a command may be called with, with the name the person gave each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Arguments {
    pub presets: Vec<(Uuid, String)>,
    pub scenes: Vec<(String, String)>,
}

impl Action {
    pub fn is_lights(&self) -> bool {
        self.group == LIGHTS
    }

    /// This action as an entry of nu9ve-commands-v1 §1, with its named arguments when it takes them.
    pub fn command(&self, arguments: Option<Vec<Argument>>) -> Command {
        let mut command = Command::new(self.id, self.title, self.group, Kind::Trigger, self.level);
        command.short = Some(self.short.into());
        command.keys = self.keys.map(Into::into);
        command.arguments = arguments;
        command
    }
}

impl Arguments {
    /// An argument in words: the name the person gave it, or that it is no longer there.
    pub fn title(&self, kind: ArgumentKind, argument: &str, lights: Option<&Snapshot>) -> String {
        match kind {
            ArgumentKind::Preset => {
                let id = Uuid::parse(argument);
                let mut presets = self.presets.iter();
                presets
                    .find(|(preset, _)| Some(preset) == id.as_ref())
                    .map_or_else(|| "preset eliminado".into(), |(_, name)| name.clone())
            }
            ArgumentKind::Scene => {
                let mut scenes = self.scenes.iter();
                scenes
                    .find(|(scene, _)| scene == argument)
                    .map_or_else(|| "escena eliminada".into(), |(_, name)| name.clone())
            }
            ArgumentKind::NoteMode => NoteMode::from_name(argument)
                .map_or(argument, |mode| mode.title())
                .into(),
            ArgumentKind::Look | ArgumentKind::LightTarget | ArgumentKind::LightStep => lights
                .and_then(|lights| lights.argument_title(kind, argument))
                .unwrap_or_else(|| argument.into()),
        }
    }

    /// An action with its argument, as one line: «Elegir preset: Clean». One Stalker does not know is its id.
    pub fn action_title(
        &self,
        action: &str,
        argument: Option<&str>,
        lights: Option<&Snapshot>,
    ) -> String {
        let Some(found) = find(action) else {
            return action.into();
        };
        match (found.argument, argument) {
            (_, None) => found.title.into(),
            (None, Some(argument)) => format!("{}: {argument}", found.title),
            (Some(kind), Some(argument)) => {
                format!("{}: {}", found.title, self.title(kind, argument, lights))
            }
        }
    }
}

/// nu9ve-commands-v1 §2: the catalog with the person's presets and scenes. Its `revision` changes whenever the
/// catalog does. The lights actions are not in it: they are offered only while the agent serves lights.
pub fn catalog(arguments: &Arguments) -> Catalog {
    let commands = offered(false).map(|action| {
        action.command(action.argument.map(|kind| {
            match kind {
                ArgumentKind::Preset => named(
                    arguments
                        .presets
                        .iter()
                        .map(|(id, name)| (id.as_str(), name.as_str())),
                ),
                ArgumentKind::Scene => named(
                    arguments
                        .scenes
                        .iter()
                        .map(|(id, name)| (id.as_str(), name.as_str())),
                ),
                ArgumentKind::NoteMode => {
                    named(NoteMode::ALL.iter().map(|mode| (mode.name(), mode.title())))
                }
                ArgumentKind::Look | ArgumentKind::LightTarget | ArgumentKind::LightStep => {
                    Vec::new()
                }
            }
        }))
    });
    Catalog::new(commands.collect())
}

/// At most the 128 arguments and 120 characters of the contract; a nameless one shows its value.
fn named<'a>(entries: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<Argument> {
    entries
        .take(128)
        .map(|(value, title)| Argument {
            value: value.into(),
            title: if title.is_empty() { value } else { title }
                .chars()
                .take(120)
                .collect(),
        })
        .collect()
}

/// How a state reads in Settings.
pub fn state_title(state: ActionState) -> &'static str {
    match state {
        ActionState::Off => "No disponible",
        ActionState::Available => "Disponible",
        ActionState::Active => "Activo",
        ActionState::Warning => "En curso",
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecordingState {
    #[default]
    Idle,
    Countdown,
    Preparing,
    Recording,
    Stopping,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotesState {
    /// No library to write to, or the microphone is denied.
    Unavailable,
    #[default]
    Idle,
    /// Taking a note, started in this form.
    Capturing(NoteMode),
    /// Saving the last one: a new note waits.
    Saving,
}

/// What the actions' states depend on, taken from the engine at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionContext {
    pub recording: RecordingState,
    pub can_record: bool,
    pub presets: Vec<Uuid>,
    pub selected_preset: Option<Uuid>,
    /// Waiting for a second press to record with low space.
    pub confirming: bool,
    pub scenes: Vec<String>,
    pub selected_scene: Option<String>,
    pub scene_window_open: bool,
    /// Whether the PiP of the active scene shows; `None` when it has none.
    pub pip: Option<bool>,
    pub notes: NotesState,
    /// The suite's lights; `None` while the agent does not serve them, and then the lights actions are off.
    pub lights: Option<Arc<Snapshot>>,
}

impl ActionContext {
    /// The arguments a command is offered with; one `None` when it takes none.
    pub fn arguments(&self, action: &Action) -> Vec<Option<String>> {
        match action.argument {
            None => vec![None],
            Some(ArgumentKind::Preset) => {
                self.presets.iter().map(|id| Some(id.to_string())).collect()
            }
            Some(ArgumentKind::Scene) => self.scenes.iter().cloned().map(Some).collect(),
            Some(ArgumentKind::NoteMode) => NoteMode::ALL
                .iter()
                .map(|mode| Some(mode.name().into()))
                .collect(),
            Some(kind) => {
                let Some(lights) = &self.lights else {
                    return Vec::new();
                };
                if kind == ArgumentKind::Look {
                    let looks = lights.looks().into_iter();
                    return looks.map(|look| Some(look.id.clone())).collect();
                }
                let targets = lights.targets();
                if kind == ArgumentKind::LightTarget {
                    return targets.map(|(id, _)| Some(id.into())).collect();
                }
                targets
                    .flat_map(|(id, _)| [true, false].map(|up| Some(StepArgument::text(id, up))))
                    .collect()
            }
        }
    }

    /// The state an action shows. One Stalker does not know is off.
    pub fn state(&self, action: &str, argument: Option<&str>) -> ActionState {
        let idle = self.recording == RecordingState::Idle;
        let available = |yes: bool| {
            if yes {
                ActionState::Available
            } else {
                ActionState::Off
            }
        };
        let lit = |yes: bool| {
            if yes {
                ActionState::Active
            } else {
                ActionState::Available
            }
        };
        match find(action).map(|action| action.id) {
            Some("recording.toggle") => match self.recording {
                _ if !self.can_record => ActionState::Off,
                RecordingState::Idle if self.confirming => ActionState::Warning,
                RecordingState::Idle => ActionState::Available,
                RecordingState::Recording => ActionState::Active,
                _ => ActionState::Warning,
            },
            Some("recording.marker") => available(self.recording == RecordingState::Recording),
            Some("preset.select") => {
                let chosen = argument
                    .and_then(Uuid::parse)
                    .filter(|id| self.presets.contains(id));
                match chosen {
                    None => ActionState::Off,
                    Some(id) if self.selected_preset.as_ref() == Some(&id) => ActionState::Active,
                    Some(_) => available(idle),
                }
            }
            Some("preset.next" | "preset.previous") => available(idle && self.presets.len() > 1),
            Some("scene.window.toggle") => lit(self.scene_window_open),
            Some("scene.select") => {
                match argument.filter(|id| self.scenes.iter().any(|scene| scene == id)) {
                    None => ActionState::Off,
                    Some(id) => lit(self.selected_scene.as_deref() == Some(id)),
                }
            }
            Some("scene.pip.toggle") => self.pip.map_or(ActionState::Off, lit),
            Some("scene.pip.corner.next") => available(self.pip == Some(true)),
            Some("notes.capture") => {
                if argument.is_some_and(|argument| NoteMode::from_name(argument).is_none()) {
                    return ActionState::Off;
                }
                match self.notes {
                    NotesState::Unavailable => ActionState::Off,
                    NotesState::Idle => ActionState::Available,
                    NotesState::Capturing(_) => ActionState::Active,
                    NotesState::Saving => ActionState::Warning,
                }
            }
            Some(id) => {
                let (Some(lights), Some(argument)) = (&self.lights, argument) else {
                    return ActionState::Off;
                };
                match id {
                    "lights.look.select" => match LookArgument::parse(argument) {
                        Some(LookArgument { look, .. }) if lights.look(&look).is_some() => {
                            lit(lights.last_look.as_ref() == Some(&look))
                        }
                        _ => ActionState::Off,
                    },
                    "lights.toggle" if lights.is_reachable(argument) => lit(lights.is_on(argument)),
                    "lights.brightness" => available(
                        StepArgument::parse(argument)
                            .is_some_and(|step| lights.is_reachable(&step.target)),
                    ),
                    _ => ActionState::Off,
                }
            }
            None => ActionState::Off,
        }
    }

    /// The light of a control with this action: its color, dim while available, and moving while it runs. `color` is
    /// the one the person gave the control. A light action shows the real color of its look or its lights.
    pub fn light(&self, action: &str, argument: Option<&str>, color: Option<Color>) -> Light {
        let real = self.real_color(action, argument);
        let color = real
            .as_deref()
            .and_then(lights::nearest)
            .or(color)
            .unwrap_or_else(|| default_color(action));
        let light = match self.state(action, argument) {
            // A recording and a note being taken breathe; a chosen preset or scene is simply lit.
            ActionState::Active if matches!(action, "recording.toggle" | "notes.capture") => {
                Light::new(Some(color), false, Motion::Pulse)
            }
            // Dark, and the warning's orange: neither has a color of its own.
            state @ (ActionState::Off | ActionState::Warning) => {
                return Light::for_state(state, color);
            }
            state => Light::for_state(state, color),
        };
        light.with_rgb(real.as_deref().and_then(Rgb::parse))
    }

    /// The light Stalker asks the suite's agent for, beyond the one the agent gives to a state (nu9ve-surface-v1 §3):
    /// a recording and a note being taken breathe, and the lights show their real color.
    pub fn requested_light(&self, action: &str, argument: Option<&str>) -> Option<Light> {
        let has_color = || {
            let real = self.real_color(action, argument);
            real.as_deref().and_then(lights::nearest).is_some()
        };
        let breathes = matches!(action, "recording.toggle" | "notes.capture")
            && self.state(action, argument) == ActionState::Active;
        (breathes || has_color()).then(|| self.light(action, argument, None))
    }

    /// `#rrggbb` of a look, or of what a target shows now.
    fn real_color(&self, action: &str, argument: Option<&str>) -> Option<String> {
        let (lights, argument) = (self.lights.as_ref()?, argument?);
        match action {
            "lights.look.select" => {
                let look = LookArgument::parse(argument)?.look;
                lights.look(&look)?.color.clone()
            }
            "lights.toggle" => lights.preview(argument),
            "lights.brightness" => lights.preview(&StepArgument::parse(argument)?.target),
            _ => None,
        }
    }
}

/// The color of an action on a controller, unless the person gives the control another.
pub fn default_color(action: &str) -> Color {
    match action {
        "recording.toggle" => Color::Red,
        "preset.select" => Color::Green,
        "scene.select" | "scene.window.toggle" => Color::Blue,
        "scene.pip.toggle" | "scene.pip.corner.next" => Color::Purple,
        "notes.capture" => Color::Cyan,
        "recording.marker" | "lights.look.select" | "lights.toggle" | "lights.brightness" => {
            Color::Yellow
        }
        _ => Color::White,
    }
}
