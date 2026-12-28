//! The scene, live. One thread owns the graphics card, the sources and the window, does what it is asked in order and
//! draws. At rest it only waits.

use crate::camera::{self, CameraInfo, Watch};
use crate::canvas::Canvas;
use crate::compositor::{Compositor, Pass, Sheet};
use crate::image::{Jpeg, Pixels, reduced};
use crate::own_window::OwnWindow;
use crate::shape::{Placement, fitted};
use crate::sources::{Setting, Sources, Wanted};
use crate::win::{or, spawn};
use crate::window::{Window, WindowEvent};
use crate::{Error, Result, code, lock};
use stalker_capture::d3d::Device;
use stalker_scene::{SceneLayout, ScenePreset, SceneSourceRef, SceneState, Size};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long the sources of a preview stay on after the last one was asked for.
pub const LEASE: Duration = Duration::from_secs(3);
/// As on the Mac: 30 pictures a second.
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 30);
/// Between two looks at a window that nobody can see, as with the session locked.
const UNSEEN: Duration = Duration::from_millis(500);
/// Before asking again for a graphics card that is not there. One that restarts takes about this.
const CARD: Duration = Duration::from_secs(1);
/// Longest side of a preview.
const PREVIEW: u32 = 640;

/// What has to be on stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub scene: ScenePreset,
    pub state: SceneState,
    /// The one for the layers that do not name a camera. If it is not connected, the first.
    pub default_camera: Option<String>,
}

impl Program {
    fn aspect(&self) -> f64 {
        let Size { width, height } = self.scene.canvas();
        if width > 0.0 && height > 0.0 {
            width / height
        } else {
            16.0 / 9.0
        }
    }

    fn layout(&self, sizes: &HashMap<SceneSourceRef, Size>) -> SceneLayout {
        SceneLayout::new(&self.scene, &self.state, sizes)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub is_camera_on: bool,
    pub problems: Vec<String>,
}

/// Who is told what happens on stage, from its thread and with nothing locked.
pub trait Listener: Send + Sync + 'static {
    fn status(&self, status: Status);

    /// The cameras there are: once at the start, and each time one is connected or leaves.
    fn cameras(&self, cameras: Vec<CameraInfo>);

    /// The person left the window here.
    fn placed(&self, place: Placement);

    /// The person closed the window. It is gone already.
    fn closed(&self);
}

enum Command {
    Show(Box<Program>, Option<Duration>),
    Open(Option<Placement>, SyncSender<Result<()>>),
    Close(SyncSender<()>),
    Preview(SyncSender<Result<Jpeg>>),
    Cameras(Vec<CameraInfo>),
    Window(WindowEvent),
    /// Something of a source changed.
    Look,
    Quit,
}

/// The scene of the process. Dropping it is [`Self::stop`].
pub struct Stage {
    commands: Sender<Command>,
    running: Mutex<Option<Running>>,
}

struct Running {
    watch: Watch,
    thread: JoinHandle<()>,
}

impl Stage {
    /// Nothing is on until a window opens or a preview is asked for. `backgrounds` is the folder of the pictures a
    /// scene can name.
    pub fn start(backgrounds: PathBuf, listener: Arc<dyn Listener>) -> Result<Self> {
        let (commands, inbox) = channel();
        let teller = commands.clone();
        let watch = Watch::start(move |cameras| {
            let _ = teller.send(Command::Cameras(cameras));
        })?;
        let outbox = commands.clone();
        let thread = spawn("stalker-scene", move || {
            Theater::new(inbox, outbox, listener, backgrounds).run();
        })?;
        Ok(Self {
            commands,
            running: Mutex::new(Some(Running { watch, thread })),
        })
    }

    /// Puts a scene on stage, with a fade over the one there was if it is being seen.
    pub fn show(&self, program: Program, fade: Option<Duration>) {
        self.send(Command::Show(Box::new(program), fade));
    }

    /// Returns when the window is open, or in front if it already was.
    pub fn open_window(&self, place: Option<Placement>) -> Result<()> {
        self.ask(|reply| Command::Open(place, reply))?
    }

    /// Returns when it is gone and its sources are off.
    pub fn close_window(&self) {
        let _ = self.ask(Command::Close);
    }

    /// The scene as it is now, and keeps its sources on for a while. Those that just started may have no picture
    /// yet, and are drawn dark gray.
    pub fn preview(&self) -> Result<Jpeg> {
        self.ask(Command::Preview)?
    }

    /// The connected cameras, asked for now. The stage learns them too.
    pub fn cameras(&self) -> Result<Vec<CameraInfo>> {
        let cameras = camera::cameras()?;
        self.send(Command::Cameras(cameras.clone()));
        Ok(cameras)
    }

    /// Returns with the cameras off, the window closed and the graphics card free, in that order.
    pub fn stop(&self) {
        let running = lock(&self.running).take();
        if let Some(Running { watch, thread }) = running {
            drop(watch);
            self.send(Command::Quit);
            // The listener may be the last to have it, and that runs in this same thread.
            if thread.thread().id() != std::thread::current().id() {
                let _ = thread.join();
            }
        }
    }

    /// Without its thread there is nobody to do it, and whoever waits for an answer gets an error.
    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    fn ask<T>(&self, command: impl FnOnce(SyncSender<T>) -> Command) -> Result<T> {
        let (reply, answer) = sync_channel(1);
        self.send(command(reply));
        answer
            .recv()
            .map_err(|_| Error::new(code::SCENE, "La escena está cerrada."))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What exists only while somebody looks. In this order it is dropped: the window's surface, the cameras, and the
/// card last.
struct Set {
    canvas: Option<Canvas>,
    sources: Sources,
    compositor: Compositor,
    sheet: Option<Sheet>,
    device: Device,
}

struct Fade {
    from: Program,
    seconds: f64,
    /// It starts with the first picture where both are.
    started: Option<Instant>,
}

struct Theater {
    inbox: Receiver<Command>,
    outbox: Sender<Command>,
    listener: Arc<dyn Listener>,
    backgrounds: PathBuf,
    own_window: Arc<OwnWindow>,
    program: Option<Program>,
    fade: Option<Fade>,
    cameras: Option<Vec<CameraInfo>>,
    window: Option<Window>,
    is_minimized: bool,
    /// Until when the previews keep the sources on.
    lease: Option<Instant>,
    set: Option<Set>,
    /// The sources may not be those that are needed.
    is_unsettled: bool,
    /// When to ask again for the graphics card, and why it is not there.
    card: Option<(Instant, String)>,
    /// What the window shows: the revision of its sources, or `None` when it has to be drawn anyway.
    drawn: Option<u64>,
    next_frame: Instant,
    told: Status,
}

impl Theater {
    fn new(
        inbox: Receiver<Command>,
        outbox: Sender<Command>,
        listener: Arc<dyn Listener>,
        backgrounds: PathBuf,
    ) -> Self {
        Self {
            inbox,
            outbox,
            listener,
            backgrounds,
            own_window: Arc::default(),
            program: None,
            fade: None,
            cameras: None,
            window: None,
            is_minimized: false,
            lease: None,
            set: None,
            is_unsettled: true,
            card: None,
            drawn: None,
            next_frame: Instant::now(),
            told: Status::default(),
        }
    }

    fn run(mut self) {
        loop {
            let first = self.wait();
            let mut commands: Vec<Command> = first.into_iter().collect();
            commands.extend(self.inbox.try_iter());
            for command in commands {
                if !self.obey(command) {
                    self.finish();
                    return;
                }
            }
            self.arrange();
            if self.is_seen() {
                self.draw();
            }
            self.tell();
        }
    }

    /// Until there is something to do. While the window is seen that is the next picture, and what is asked for waits
    /// for it: `sleep` is precise and waiting on the channel is not.
    fn wait(&mut self) -> Option<Command> {
        let now = Instant::now();
        if self.is_seen() && self.set.is_some() {
            if let Some(left) = self.next_frame.checked_duration_since(now) {
                std::thread::sleep(left);
            }
            return None;
        }
        let retry = self.set.as_ref().and_then(|set| set.sources.next_run());
        let card = self.card.as_ref().map(|(when, _)| *when);
        let due = [self.lease, retry, card].into_iter().flatten().min();
        let Some(due) = due else {
            return Some(self.inbox.recv().unwrap_or(Command::Quit));
        };
        match self.inbox.recv_timeout(due.saturating_duration_since(now)) {
            Ok(command) => Some(command),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Command::Quit),
        }
    }

    /// `false` when it is over.
    fn obey(&mut self, command: Command) -> bool {
        match command {
            Command::Show(program, fade) => self.show(*program, fade),
            Command::Open(place, reply) => {
                let opened = self.open(place);
                let _ = reply.send(opened);
            }
            Command::Close(reply) => {
                self.close();
                let _ = reply.send(());
            }
            Command::Preview(reply) => {
                let picture = self.preview();
                let _ = reply.send(picture);
            }
            Command::Cameras(cameras) => {
                self.cameras = Some(cameras.clone());
                self.is_unsettled = true;
                self.listener.cameras(cameras);
            }
            Command::Window(WindowEvent::Closing) => {
                // Pressed twice, the second one finds it closed.
                if self.window.is_some() {
                    self.close();
                    self.listener.closed();
                }
            }
            Command::Window(WindowEvent::Minimized(is_minimized)) => {
                self.is_minimized = is_minimized;
                self.drawn = None;
            }
            Command::Window(WindowEvent::Placed(place)) => self.listener.placed(place),
            Command::Look => {
                if let Some(set) = &mut self.set {
                    set.sources.check();
                }
                self.drawn = None;
            }
            Command::Quit => return false,
        }
        true
    }

    fn show(&mut self, program: Program, fade: Option<Duration>) {
        let before = self.program.replace(program);
        self.is_unsettled = true;
        self.drawn = None;
        let Some(before) = before else { return };
        if let (Some(length), true) = (fade.filter(|fade| !fade.is_zero()), self.is_seen()) {
            self.fade = Some(Fade {
                from: before,
                seconds: length.as_secs_f64(),
                started: None,
            });
        } else if self
            .program
            .as_ref()
            .is_some_and(|now| now.scene.id != before.scene.id)
        {
            // A cut ends the fade there was; an edit of the scene that is coming in does not.
            self.fade = None;
        }
        if let (Some(window), Some(program)) = (&self.window, &self.program) {
            window.reshape(program.aspect());
        }
    }

    fn open(&mut self, place: Option<Placement>) -> Result<()> {
        if let Some(window) = &self.window {
            window.raise();
            return Ok(());
        }
        let aspect = self.program.as_ref().map_or(16.0 / 9.0, Program::aspect);
        let events = self.outbox.clone();
        let window = Window::open(
            aspect,
            place,
            Box::new(move |event| {
                let _ = events.send(Command::Window(event));
            }),
        )?;
        self.own_window.set(Some(window.handle()));
        self.window = Some(window);
        self.is_minimized = false;
        self.drawn = None;
        self.next_frame = Instant::now();
        Ok(())
    }

    /// The surface goes first, then what nobody needs anymore, and then the window.
    fn close(&mut self) {
        let Some(window) = self.window.take() else {
            return;
        };
        self.fade = None;
        self.own_window.set(None);
        if self.lease.is_none() {
            self.leave();
        } else if let Some(set) = &mut self.set {
            set.canvas = None;
        }
        self.is_unsettled = true;
        window.close();
    }

    /// Turns everything off, and frees the graphics card.
    fn leave(&mut self) {
        self.set = None;
        self.card = None;
        self.is_unsettled = true;
    }

    fn finish(mut self) {
        self.lease = None;
        self.close();
        self.leave();
        // Where the window was left is the last thing it said.
        for command in self.inbox.try_iter() {
            if let Command::Window(WindowEvent::Placed(place)) = command {
                self.listener.placed(place);
            }
        }
        self.tell();
    }

    fn is_seen(&self) -> bool {
        self.window.is_some() && !self.is_minimized
    }

    /// Makes what is on match who is looking.
    fn arrange(&mut self) {
        let now = Instant::now();
        self.lease = self.lease.filter(|lease| *lease > now);
        if !self.is_seen() && self.lease.is_none() {
            self.fade = None;
            if self.set.is_some() || self.card.is_some() {
                self.leave();
            }
            return;
        }
        if self
            .set
            .as_ref()
            .is_some_and(|set| set.device.lost().is_some())
        {
            // Everything made with it is useless. The next one is asked for right away, and again if it fails.
            self.leave();
        }
        if self.set.is_none() {
            if self.card.as_ref().is_some_and(|(when, _)| *when > now) {
                return;
            }
            match self.make_set() {
                Ok(set) => {
                    self.set = Some(set);
                    self.card = None;
                    self.is_unsettled = true;
                    self.drawn = None;
                }
                Err(error) => {
                    self.card = Some((now + CARD, error.message));
                    return;
                }
            }
        }
        self.settle(now);
    }

    fn make_set(&self) -> Result<Set> {
        let device = Device::new()?;
        let outbox = self.outbox.clone();
        let sources = Sources::new(Setting {
            device: device.clone(),
            own_window: Arc::clone(&self.own_window),
            backgrounds: self.backgrounds.clone(),
            changed: Arc::new(move || {
                let _ = outbox.send(Command::Look);
            }),
        });
        Ok(Set {
            canvas: None,
            sources,
            compositor: Compositor::new(&device)?,
            sheet: None,
            device,
        })
    }

    /// Runs the sources of the scene, and those of the one that is leaving.
    fn settle(&mut self, now: Instant) {
        let (Some(set), Some(program)) = (&mut self.set, &self.program) else {
            return;
        };
        let is_due = set.sources.next_run().is_some_and(|when| when <= now);
        if !self.is_unsettled && !is_due {
            return;
        }
        let mut sources = program.scene.sources();
        if let Some(fade) = &self.fade {
            sources.extend(fade.from.scene.sources());
        }
        set.sources.run(&Wanted {
            sources: &sources,
            cameras: self.cameras.as_deref(),
            default_camera: program.default_camera.as_deref(),
        });
        self.is_unsettled = false;
        self.drawn = None;
    }

    /// One picture of the window, unless nothing changed since the last.
    fn draw(&mut self) {
        let now = Instant::now();
        // Late, it does not run to catch up.
        self.next_frame = (self.next_frame + FRAME).max(now);
        let passes = self.passes(now);
        let (Some(set), Some(window), Some(program)) = (&mut self.set, &self.window, &self.program)
        else {
            return;
        };
        let size = window.size();
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        let revision = set.sources.revision();
        let is_same = set
            .canvas
            .as_ref()
            .is_some_and(|canvas| canvas.size() == size);
        if is_same && self.fade.is_none() && self.drawn == Some(revision) {
            return;
        }
        let area = fitted(size.0, size.1, program.aspect());
        match set.paint(window, size, area, &passes) {
            Ok(true) => self.drawn = Some(revision),
            Ok(false) => self.next_frame = now + UNSEEN,
            // A lost card is seen in `arrange`. For anything else, the surface is made again.
            Err(error) => {
                set.canvas = None;
                let problem = or("No se pudo dibujar la escena")(error).message;
                if set.device.lost().is_none() {
                    self.leave();
                    self.card = Some((now + CARD, problem));
                }
            }
        }
    }

    /// The scene, over the one that leaves while there is one.
    fn passes(&mut self, now: Instant) -> Vec<(Program, f64)> {
        let Some(program) = self.program.clone() else {
            return Vec::new();
        };
        let progress = self.fade.as_mut().map(|fade| {
            let started = *fade.started.get_or_insert(now);
            now.duration_since(started).as_secs_f64() / fade.seconds
        });
        match (progress, &self.fade) {
            (Some(progress), Some(fade)) if progress < 1.0 => {
                vec![(fade.from.clone(), 1.0), (program, progress)]
            }
            (Some(_), _) => {
                self.fade = None;
                self.is_unsettled = true;
                vec![(program, 1.0)]
            }
            _ => vec![(program, 1.0)],
        }
    }

    fn preview(&mut self) -> Result<Jpeg> {
        self.lease = Some(Instant::now() + LEASE);
        self.arrange();
        let passes = self.passes(Instant::now());
        let Some(program) = &self.program else {
            return Err(Error::new(code::SCENE, "No hay ninguna escena."));
        };
        let canvas = program.scene.canvas();
        let size = reduced(canvas.width as u32, canvas.height as u32, PREVIEW);
        let Some(set) = &mut self.set else {
            let problem = self.card.as_ref().map(|(_, problem)| problem.clone());
            return Err(Error::new(
                code::SCENE,
                problem.unwrap_or_else(|| "No se pudo preparar la escena.".to_owned()),
            ));
        };
        set.preview(size, &passes)
            .map_err(or("No se pudo preparar la vista previa de la escena"))
    }

    fn tell(&mut self) {
        let mut status = Status::default();
        if let Some(set) = &self.set {
            status.is_camera_on = set.sources.is_camera_on();
            status.problems = set.sources.problems();
        }
        if let Some((_, problem)) = &self.card {
            status.problems.push(problem.clone());
        }
        if status != self.told {
            self.told = status.clone();
            self.listener.status(status);
        }
    }
}

impl Set {
    /// `false` when nobody can see it.
    fn paint(
        &mut self,
        window: &Window,
        size: (u32, u32),
        area: [f32; 4],
        passes: &[(Program, f64)],
    ) -> windows::core::Result<bool> {
        let canvas = match &mut self.canvas {
            Some(canvas) => canvas,
            None => self
                .canvas
                .insert(Canvas::new(&self.device, window.handle(), size)?),
        };
        let view = canvas.view(size)?;
        compose(&self.sources, &self.compositor, &view, area, passes);
        canvas.present()
    }

    fn preview(
        &mut self,
        size: (u32, u32),
        passes: &[(Program, f64)],
    ) -> windows::core::Result<Jpeg> {
        let sheet = match self.sheet.take().filter(|sheet| sheet.size == size) {
            Some(sheet) => sheet,
            None => Sheet::new(&self.device, size)?,
        };
        let area = [0.0, 0.0, size.0 as f32, size.1 as f32];
        compose(&self.sources, &self.compositor, &sheet.view, area, passes);
        let pixels = Pixels::read(&self.device, &sheet.texture)?;
        self.sheet = Some(sheet);
        pixels.jpeg()
    }
}

fn compose(
    sources: &Sources,
    compositor: &Compositor,
    view: &windows::Win32::Graphics::Direct3D11::ID3D11RenderTargetView,
    area: [f32; 4],
    programs: &[(Program, f64)],
) {
    let mut seen = HashSet::new();
    for (program, _) in programs {
        seen.extend(program.scene.sources());
    }
    let fills = sources.fills(&seen);
    let sizes = fills
        .iter()
        .filter_map(|(source, fill)| match fill {
            crate::compositor::Fill::Picture { size, .. } => Some((source.clone(), *size)),
            crate::compositor::Fill::Color(_) => None,
        })
        .collect();
    let passes: Vec<Pass> = programs
        .iter()
        .map(|(program, weight)| Pass {
            layout: program.layout(&sizes),
            weight: *weight,
        })
        .collect();
    compositor.draw(view, area, &passes, &fills);
}

/// None of these opens a window, a camera or a capture: their scenes only have colors.
#[cfg(test)]
mod tests {
    use super::*;
    use stalker_scene::SceneLayer;

    #[derive(Default)]
    struct Heard {
        status: Mutex<Vec<Status>>,
    }

    impl Listener for Heard {
        fn status(&self, status: Status) {
            lock(&self.status).push(status);
        }

        fn cameras(&self, _cameras: Vec<CameraInfo>) {}

        fn placed(&self, _place: Placement) {}

        fn closed(&self) {}
    }

    fn color(id: &str) -> SceneLayer {
        SceneLayer::new(SceneSourceRef::Background { id: id.to_owned() })
    }

    fn program(id: &str, layers: Vec<SceneLayer>) -> Program {
        Program {
            scene: ScenePreset::new(id, id, layers),
            state: SceneState::new(id),
            default_camera: None,
        }
    }

    fn theater() -> Theater {
        let (outbox, inbox) = channel();
        let heard: Arc<dyn Listener> = Arc::new(Heard::default());
        Theater::new(inbox, outbox, heard, PathBuf::new())
    }

    #[test]
    fn a_fade_starts_with_its_first_picture_and_ends() {
        let mut theater = theater();
        theater.program = Some(program("b", vec![color("white")]));
        theater.fade = Some(Fade {
            from: program("a", vec![color("black")]),
            seconds: 2.0,
            started: None,
        });
        let start = Instant::now();
        let weights = |passes: Vec<(Program, f64)>| -> Vec<(String, f64)> {
            passes
                .into_iter()
                .map(|(program, weight)| (program.scene.id, weight))
                .collect()
        };
        let named = |id: &str, weight| (id.to_owned(), weight);
        assert_eq!(
            weights(theater.passes(start)),
            [named("a", 1.0), named("b", 0.0)]
        );
        assert_eq!(
            weights(theater.passes(start + Duration::from_secs(1))),
            [named("a", 1.0), named("b", 0.5)]
        );
        theater.is_unsettled = false;
        assert_eq!(
            weights(theater.passes(start + Duration::from_secs(2))),
            [named("b", 1.0)]
        );
        // The sources of the one that left go too.
        assert!(theater.fade.is_none() && theater.is_unsettled);
    }

    #[test]
    fn without_anyone_looking_there_is_no_fade_and_nothing_is_on() {
        let mut theater = theater();
        theater.show(program("a", vec![color("black")]), None);
        theater.show(
            program("b", vec![color("white")]),
            Some(Duration::from_secs(1)),
        );
        assert!(theater.fade.is_none());
        theater.arrange();
        assert!(theater.set.is_none() && theater.card.is_none());
    }

    #[test]
    fn a_preview_is_small_and_leaves_with_its_lease() {
        if Device::new().is_err() {
            return;
        }
        let mut theater = theater();
        assert!(theater.preview().is_err());
        theater.show(program("a", vec![color("#00ff00")]), None);
        let jpeg = theater.preview().unwrap();
        assert_eq!((jpeg.width, jpeg.height), (640, 360));
        assert_eq!(jpeg.bytes[..3], [0xFF, 0xD8, 0xFF]);
        assert!(theater.set.is_some());
        theater.lease = Some(Instant::now());
        theater.arrange();
        assert!(theater.set.is_none());
    }
}
