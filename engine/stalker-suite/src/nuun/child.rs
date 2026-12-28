//! nüün's engine as a child that speaks lines (nu9ve-engine-v1 §1).
//!
//! The core has a client for this (`nu9ve_ipc::child`), but on Windows it opens a console window for the child, so
//! Stalker starts its own. The rules are the same: what does not answer in time, answers too much or breaks the
//! protocol is ended.

use super::{Conversation, Nuun, PROTOCOL, Problem, code, failed};
use nu9ve_ipc::child::Checks;
use serde_json::{Map, Value, json};
use stalker_session::Error;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// A library with every session there is takes much less.
const MAX_REPLY: usize = 16 << 20;
/// It may be the first time Windows reads the program.
const START_LIMIT: Duration = Duration::from_secs(10);
/// How long it has to leave by itself.
const GRACE: Duration = Duration::from_millis(500);
const BEAT: Duration = Duration::from_millis(5);

/// nüün's engine at a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NuunEngine {
    pub program: PathBuf,
    pub arguments: Vec<OsString>,
}

impl NuunEngine {
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
            arguments: vec!["serve".into()],
        }
    }

    fn start(&self) -> io::Result<Talk> {
        let mut command = Command::new(&self.program);
        command
            .args(&self.arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Not the folder of Stalker, which could not be removed meanwhile.
        if let Some(folder) = self.program.parent() {
            command.current_dir(folder);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        // From here on, `Talk` ends the process however this goes.
        let mut talk = Talk {
            process: command.spawn()?,
            stdin: None,
            lines: channel().1,
            last_id: 0,
            info: Value::Null,
            is_broken: false,
        };
        talk.stdin = talk.process.stdin.take();
        let stdout = talk
            .process
            .stdout
            .take()
            .ok_or(io::ErrorKind::BrokenPipe)?;
        let (sender, lines) = channel();
        talk.lines = lines;
        std::thread::Builder::new()
            .name("stalker-nuun".to_owned())
            .spawn(move || read_lines(stdout, &sender))?;
        Ok(talk)
    }
}

impl Nuun for NuunEngine {
    fn open(&self) -> Result<Box<dyn Conversation>, Problem> {
        let mut talk = self.start().map_err(|error| {
            Problem::Unknown(failed(match error.kind() {
                io::ErrorKind::NotFound => "El motor de nüün ya no está donde estaba.".to_owned(),
                io::ErrorKind::PermissionDenied => {
                    "Windows no dejó abrir el motor de nüün.".to_owned()
                }
                _ => format!("El motor de nüün no se pudo abrir: {error}."),
            }))
        })?;
        let info = talk.ask("engine_info", json!({}), START_LIMIT)?;
        let checks = Checks {
            contract: true,
            protocol: Some(PROTOCOL.to_owned()),
            methods: Vec::new(),
        };
        checks.check(&info).map_err(|reason| {
            Problem::Unknown(Error::new(
                code::INCOMPATIBLE,
                format!("Ese motor no es de una nüün que Stalker entienda ({reason})."),
            ))
        })?;
        talk.info = info;
        Ok(Box::new(talk))
    }
}

enum Line {
    Whole(Vec<u8>),
    TooLong,
}

fn read_lines(stdout: ChildStdout, lines: &Sender<Line>) {
    let mut reader = BufReader::new(stdout);
    loop {
        let mut line = Vec::new();
        let read = (&mut reader)
            .take(MAX_REPLY as u64 + 1)
            .read_until(b'\n', &mut line);
        let line = match read {
            Ok(0) | Err(_) => return,
            Ok(_) if line.last() == Some(&b'\n') => Line::Whole(line),
            Ok(_) if line.len() > MAX_REPLY => Line::TooLong,
            // The end cut it: the answer did not arrive.
            Ok(_) => return,
        };
        let is_last = matches!(line, Line::TooLong);
        if lines.send(line).is_err() || is_last {
            return;
        }
    }
}

struct Talk {
    process: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<Line>,
    last_id: u64,
    info: Value,
    is_broken: bool,
}

impl Talk {
    /// Ends it: nobody waits for an answer that would come late.
    fn broke(&mut self, message: &str) -> Problem {
        self.is_broken = true;
        self.end();
        Problem::Unknown(failed(message))
    }

    fn end(&mut self) {
        self.stdin = None;
        if matches!(self.process.try_wait(), Ok(None)) {
            let _ = self.process.kill();
        }
        let _ = self.process.wait();
    }
}

impl Conversation for Talk {
    fn info(&self) -> &Value {
        &self.info
    }

    fn ask(&mut self, method: &str, params: Value, limit: Duration) -> Result<Value, Problem> {
        if self.is_broken {
            return Err(Problem::Unknown(failed("nüün dejó de responder.")));
        }
        self.last_id += 1;
        let id = self.last_id;
        let mut request =
            nu9ve_json::canonical(&json!({"id": id, "method": method, "params": params}));
        request.push(b'\n');
        let is_sent = self
            .stdin
            .as_mut()
            .is_some_and(|stdin| stdin.write_all(&request).is_ok() && stdin.flush().is_ok());
        if !is_sent {
            return Err(self.broke("nüün se cerró sin responder."));
        }
        let deadline = Instant::now() + limit;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(Line::Whole(line)) if line.iter().all(u8::is_ascii_whitespace) => {}
                Ok(Line::Whole(line)) => {
                    return answer(&line, id).unwrap_or_else(|| {
                        Err(self.broke("nüün respondió algo que no se entiende."))
                    });
                }
                Ok(Line::TooLong) => {
                    return Err(self.broke("nüün respondió más de lo que Stalker lee."));
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err(self.broke("nüün no respondió a tiempo."));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(self.broke("nüün se cerró sin responder."));
                }
            }
        }
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        // Without its input it ends by itself.
        self.stdin = None;
        let deadline = Instant::now() + GRACE;
        while !self.is_broken
            && Instant::now() < deadline
            && matches!(self.process.try_wait(), Ok(None))
        {
            std::thread::sleep(BEAT);
        }
        self.end();
    }
}

/// The envelope of nu9ve-engine-v1 §3 for the question `id`. `None` when it is not one.
fn answer(line: &[u8], id: u64) -> Option<Result<Value, Problem>> {
    let mut reply: Map<String, Value> = serde_json::from_slice(line).ok()?;
    if reply.get("id").and_then(Value::as_u64) != Some(id) {
        return None;
    }
    if reply.get("ok")?.as_bool()? {
        return reply.remove("data").map(Ok);
    }
    let error = reply.get("error")?;
    Some(Err(Problem::Refused(Error::new(
        error["code"].as_str()?,
        error["message"].as_str().unwrap_or("error sin detalle"),
    ))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_the_one_of_its_question() {
        let read = |line: &str| answer(line.as_bytes(), 3);
        assert_eq!(
            read(r#"{"id":3,"ok":true,"data":[1]}"#),
            Some(Ok(json!([1])))
        );
        assert_eq!(
            read(r#"{"id":3,"ok":false,"error":{"code":"busy","message":"Ocupada"}}"#),
            Some(Err(Problem::Refused(Error::new("busy", "Ocupada"))))
        );
        for wrong in [
            r#"{"id":2,"ok":true,"data":1}"#,
            r#"{"id":3,"ok":true}"#,
            r#"{"id":3,"ok":false,"error":{}}"#,
            r#"{"id":3,"data":1}"#,
            "hola",
            "[]",
        ] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_program_that_is_not_there_is_an_error_without_its_path() {
        let folder = tempfile::tempdir().unwrap();
        let engine = NuunEngine::new(folder.path().join("nuun-engine.exe"));
        let Err(Problem::Unknown(error)) = engine.open() else {
            panic!("se abrió");
        };
        assert_eq!(error.code, code::FAILED);
        assert!(!error.message.contains("nuun-engine"));
    }

    #[cfg(windows)]
    fn command(line: &str) -> NuunEngine {
        let system = std::env::var_os("SystemRoot").unwrap();
        NuunEngine {
            program: PathBuf::from(system).join("System32").join("cmd.exe"),
            arguments: ["/d", "/c", line].map(OsString::from).to_vec(),
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_leaves_or_talks_nonsense_is_not_nuun() {
        for line in ["exit 0", "echo hola"] {
            let Err(Problem::Unknown(error)) = command(line).open() else {
                panic!("se abrió: {line}");
            };
            assert_eq!(error.code, code::FAILED, "{line}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn who_does_not_answer_is_ended_when_the_time_is_up() {
        let mut talk = command("set /p a= & set /p b=").start().unwrap();
        let start = Instant::now();
        let error = talk
            .ask("projects", json!({}), Duration::from_millis(50))
            .unwrap_err();
        assert!(matches!(error, Problem::Unknown(_)));
        assert!(start.elapsed() < Duration::from_secs(30));
        assert!(!matches!(talk.process.try_wait(), Ok(None)));
        assert!(
            talk.ask("projects", json!({}), Duration::from_secs(60))
                .is_err()
        );
    }
}
