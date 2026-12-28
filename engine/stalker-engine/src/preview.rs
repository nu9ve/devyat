//! `sources` and `preview`: what can be recorded, and a picture of what the preset will record. Both take tenths of
//! a second, on the thread of who asked.

use crate::app::Engine;
use crate::error::{Answer, Failure, code};
use crate::lock;
use crate::params::Params;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use stalker_session::{CaptureMode, RecordingPreset};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

pub(crate) const METHODS: &[&str] = &["sources", "preview"];

pub(crate) fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    match method {
        "sources" => {
            let mode: CaptureMode = serde_json::from_value(params.required("mode")?.clone())
                .map_err(|_| Failure::invalid("mode tiene que ser display, window o region."))?;
            let lists = engine.devices.sources(mode)?;
            serde_json::to_value(lists).map_err(|_| internal())
        }
        "preview" => engine.preview(),
        _ => Err(crate::dispatch::unknown(method)),
    }
}

fn internal() -> Failure {
    Failure::new(code::INTERNAL, "El motor no pudo preparar la respuesta.")
}

/// The picture being taken. Who asks for the same one meanwhile waits for it instead of taking another.
#[derive(Default)]
pub(crate) struct Previews {
    current: Mutex<Option<Arc<Flight>>>,
}

struct Flight {
    preset: RecordingPreset,
    answer: Mutex<Option<Answer>>,
    landed: Condvar,
}

impl Flight {
    fn wait(&self) -> Answer {
        let mut answer = lock(&self.answer);
        loop {
            if let Some(answer) = &*answer {
                return answer.clone();
            }
            answer = self
                .landed
                .wait(answer)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Previews {
    /// `take` runs in one thread at a time.
    fn join(&self, preset: &RecordingPreset, take: impl Fn(&RecordingPreset) -> Answer) -> Answer {
        loop {
            let (flight, is_mine) = {
                let mut current = lock(&self.current);
                match &*current {
                    Some(flight) => (Arc::clone(flight), false),
                    None => {
                        let flight = Arc::new(Flight {
                            preset: preset.clone(),
                            answer: Mutex::default(),
                            landed: Condvar::new(),
                        });
                        *current = Some(Arc::clone(&flight));
                        (flight, true)
                    }
                }
            };
            if is_mine {
                // Whoever waits must hear something, even of a defect.
                let answer = catch_unwind(AssertUnwindSafe(|| take(preset)))
                    .unwrap_or_else(|_| Err(internal()));
                *lock(&self.current) = None;
                *lock(&flight.answer) = Some(answer.clone());
                flight.landed.notify_all();
                return answer;
            }
            let answer = flight.wait();
            if flight.preset == *preset {
                return answer;
            }
        }
    }
}

impl Engine {
    fn preview(&self) -> Answer {
        let preset = self
            .shared
            .read(|state| state.is_idle().then(|| state.preset().cloned()))
            .ok_or_else(|| Failure::new(code::BUSY, "No hay vista previa mientras se graba."))?
            .ok_or_else(|| Failure::new(code::NOT_FOUND, "No hay un preset elegido."))?;
        self.previews.join(&preset, |preset| {
            let picture = self.devices.preview(preset)?;
            Ok::<Value, Failure>(json!({
                "jpeg_base64": STANDARD.encode(&picture.jpeg),
                "width": picture.width,
                "height": picture.height,
                "highlight": picture.highlight,
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn two_previews_of_a_preset_are_one() {
        let previews = Previews::default();
        let preset = RecordingPreset::new("Prueba").unwrap();
        let taken = AtomicUsize::new(0);
        let started = Barrier::new(2);
        std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                previews.join(&preset, |_| {
                    started.wait();
                    // Long enough for the second one to find it.
                    std::thread::sleep(Duration::from_millis(200));
                    Ok(json!(taken.fetch_add(1, Ordering::SeqCst)))
                })
            });
            started.wait();
            let second = previews.join(&preset, |_| Ok(json!("otra")));
            assert_eq!(second, first.join().unwrap());
        });
        assert_eq!(taken.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_defect_does_not_leave_anyone_waiting() {
        let previews = Previews::default();
        let preset = RecordingPreset::new("Prueba").unwrap();
        let failed = previews.join(&preset, |_| panic!("defecto"));
        assert_eq!(failed.unwrap_err().code, code::INTERNAL);
        assert_eq!(previews.join(&preset, |_| Ok(json!(1))), Ok(json!(1)));
    }
}
