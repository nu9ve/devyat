//! Asks nüün for the change. What is being asked is written first: after a cut, asking for the same again goes on with
//! the same operation instead of starting another one.

use super::super::{Conversation, Nuun, Problem, has_method};
use super::disk::{self, unsafe_path};
use super::{APPLIED, METHOD, RESULT_SCHEMA, RetitleResult, code};
use crate::files;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stalker_session::{Error, Result, SessionManifest, SessionProject, SessionStatus};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(60);
const LIST_LIMIT: Duration = Duration::from_secs(20);
const INTENT: &str = "client-intent.json";
const MAX_INTENT: u64 = 1 << 16;

/// One change of project, seen from who asks for it.
pub struct RetitleClient<'a> {
    pub nuun: &'a dyn Nuun,
    /// Which nüün it is ([`super::super::Located::name`]): an operation goes on with the one that started it.
    pub engine: &'a str,
    /// [`crate::Paths::retitle`].
    pub state: &'a Path,
}

/// `client-intent.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Intent {
    operation: String,
    path: String,
    session: String,
    sha: String,
    project: SessionProject,
    script: String,
}

impl RetitleClient<'_> {
    /// Where the session is now, and its manifest. After an error the session is whole: either nothing changed, or
    /// the same request finishes it.
    pub fn run(
        &self,
        bundle: &Path,
        project: &SessionProject,
    ) -> Result<(PathBuf, SessionManifest)> {
        let bundle = disk::canonical_bundle(bundle)?;
        project.validate()?;
        if project.version != SessionProject::CURRENT_VERSION {
            return Err(Error::new(
                code::UNSUPPORTED_VERSION,
                "Ese proyecto es de una versión más reciente de Stalker.",
            ));
        }
        // Before anything is written: without nüün there is no attempt to go on with.
        let mut talk = self.nuun.open()?;
        if !has_method(talk.info(), METHOD) {
            return Err(Error::new(
                code::NOT_SUPPORTED,
                "Esta nüün todavía no cambia el proyecto de una sesión guardada.",
            ));
        }
        let _exclusion = disk::lock(&self.state.join("client.lock"))?;
        let intent = self.intent(&bundle, project)?;
        let request = json!({
            "operation_id": intent.operation,
            "path": intent.path,
            "session_id": intent.session,
            "expected_manifest_sha256": intent.sha,
            "project": intent.project,
        });
        let answer = match talk.ask(METHOD, request, LIMIT) {
            Ok(answer) => answer,
            // It may be doing it: the attempt stays.
            Err(Problem::Unknown(error)) => return Err(error),
            Err(Problem::Refused(error)) => {
                // Only nüün's own list says that it never started.
                if !is_listed(talk.as_mut(), &intent.operation) {
                    self.forget()?;
                }
                return Err(Error::new(
                    &error.code,
                    format!("{} Operación: {}.", error.message, intent.operation),
                ));
            }
        };
        let done = self.checked(&answer, &intent, &bundle)?;
        self.forget()?;
        Ok(done)
    }

    /// The attempt that was left, if it is this same one, or a new one, already on disk.
    fn intent(&self, bundle: &Path, project: &SessionProject) -> Result<Intent> {
        let file = self.state.join(INTENT);
        let path = bundle.to_string_lossy().into_owned();
        let stored = files::read_capped(&file, MAX_INTENT)
            .map_err(|error| files::storage("leer", &file, &error))?;
        if let Some(bytes) = stored {
            let intent: Intent = serde_json::from_slice(&bytes).map_err(|_| {
                Error::new(
                    code::RECOVERY_REQUIRED,
                    "El intento anterior no se puede leer; se conserva sin tocar nada.",
                )
            })?;
            if intent.path == path && intent.project == *project && intent.script == self.engine {
                return Ok(intent);
            }
            return Err(Error::new(
                code::PENDING,
                format!(
                    "Hay un cambio pendiente de {} a {} · {}. Termina ése, con el mismo proyecto y la misma nüün, antes de empezar otro.",
                    files::name(Path::new(&intent.path)),
                    intent.project.country,
                    intent.project.name
                ),
            ));
        }
        let raw = disk::raw_manifest(bundle)?;
        let manifest = SessionManifest::from_json(&raw)?;
        manifest.validate()?;
        if manifest.status != SessionStatus::Completed {
            return Err(Error::new(
                code::INVALID_REQUEST,
                "Sólo se cambia el proyecto de una sesión completa.",
            ));
        }
        let intent = Intent {
            operation: nu9ve_json::uid()?.to_ascii_lowercase(),
            path,
            session: manifest.session_id.to_lowercase(),
            sha: nu9ve_json::sha256_hex(&raw),
            project: project.clone(),
            script: self.engine.to_owned(),
        };
        let bytes = serde_json::to_vec(&intent).map_err(|error| {
            Error::new(
                stalker_session::code::STORAGE,
                format!("No se pudo escribir el intento: {error}."),
            )
        })?;
        disk::replace(&file, &bytes)?;
        Ok(intent)
    }

    fn forget(&self) -> Result<()> {
        let file = self.state.join(INTENT);
        std::fs::remove_file(&file).map_err(|error| files::storage("quitar", &file, &error))?;
        disk::sync(self.state)
    }

    /// nüün's word is not enough: the session has to be there, with what was asked.
    fn checked(
        &self,
        answer: &Value,
        intent: &Intent,
        bundle: &Path,
    ) -> Result<(PathBuf, SessionManifest)> {
        let unknown = |message: &str| {
            Error::new(
                code::COORDINATOR_UNKNOWN,
                format!("{message} Se conserva el intento {}.", intent.operation),
            )
        };
        if answer["schema"] != "nuun-retitle-operation/1" || answer["state"] != APPLIED {
            return Err(unknown("nüün no confirmó el cambio."));
        }
        let result: RetitleResult = serde_json::from_value(answer["result"].clone())
            .map_err(|_| unknown("nüün no dijo cómo quedó la sesión."))?;
        let is_ours = result.schema == RESULT_SCHEMA
            && result.status == APPLIED
            && result.operation_id == intent.operation
            && result.session_id == intent.session
            && result.project.as_ref() == Some(&intent.project)
            && result.previous_manifest_sha256.as_ref() == Some(&intent.sha);
        let Some(path) = result.path.filter(|_| is_ours) else {
            return Err(unknown("nüün confirmó otro cambio."));
        };
        let target = PathBuf::from(path);
        if target.parent() != bundle.parent() {
            return Err(unsafe_path("La sesión quedó fuera de su biblioteca."));
        }
        let changed = || {
            Error::new(
                code::REVISION_MISMATCH,
                "La sesión ya no es como nüün la dejó; revísala.",
            )
        };
        let raw = disk::raw_manifest(&target)?;
        if Some(nu9ve_json::sha256_hex(&raw)) != result.manifest_sha256 {
            return Err(changed());
        }
        let manifest = SessionManifest::from_json(&raw)?;
        manifest.validate()?;
        if manifest.session_id.to_lowercase() != intent.session
            || manifest.project.as_ref() != Some(&intent.project)
            || manifest.status != SessionStatus::Completed
        {
            return Err(changed());
        }
        Ok((target, manifest))
    }
}

/// Whether nüün keeps the operation. When it does not say, it may.
fn is_listed(talk: &mut dyn Conversation, operation: &str) -> bool {
    let Ok(Value::Array(operations)) = talk.ask("retitle_operations", json!({}), LIST_LIMIT) else {
        return true;
    };
    operations
        .iter()
        .any(|row| row["request"]["operation_id"] == operation)
}

#[cfg(test)]
mod tests {
    use super::super::super::fake::FakeNuun;
    use super::super::super::{code as nuun_code, failed};
    use super::super::patch;
    use super::super::testing::{finished, project};
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    struct Rig {
        root: TempDir,
        bundle: PathBuf,
    }

    impl Rig {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let (bundle, _) = finished(&root.path().join("Videos"), Some(project("viejo", "mx")));
            Self { root, bundle }
        }

        fn state(&self) -> PathBuf {
            self.root.path().join("retitle")
        }

        fn run(&self, nuun: &FakeNuun, name: &str) -> Result<(PathBuf, SessionManifest)> {
            RetitleClient {
                nuun,
                engine: "nuun-engine",
                state: &self.state(),
            }
            .run(&self.bundle, &project(name, "mx"))
        }

        fn has_intent(&self) -> bool {
            self.state().join(INTENT).exists()
        }
    }

    /// Does what nüün and the producer do, without their locks.
    fn change(params: &Value) -> Value {
        let source = PathBuf::from(params["path"].as_str().unwrap());
        let target = source.with_file_name("nueva[].stalker");
        fs::rename(&source, &target).unwrap();
        let project: SessionProject = serde_json::from_value(params["project"].clone()).unwrap();
        let file = target.join(stalker_session::MANIFEST);
        let raw = patch::with_project(&fs::read(&file).unwrap(), &project).unwrap();
        fs::write(&file, &raw).unwrap();
        json!({"schema": "nuun-retitle-operation/1", "state": "applied", "result": {
            "schema": RESULT_SCHEMA, "operation_id": params["operation_id"],
            "session_id": params["session_id"], "status": "applied",
            "path": target.to_string_lossy(), "project": project,
            "previous_manifest_sha256": params["expected_manifest_sha256"],
            "manifest_sha256": nu9ve_json::sha256_hex(&raw),
        }})
    }

    #[test]
    fn what_nuun_applied_is_checked_and_the_attempt_forgotten() {
        let rig = Rig::new();
        let nuun = FakeNuun::new(|_, params| Ok(change(params)));
        let (path, manifest) = rig.run(&nuun, "nuevo").unwrap();
        assert!(path.ends_with("nueva[].stalker") && path.is_dir());
        assert_eq!(manifest.project, Some(project("nuevo", "mx")));
        assert!(!rig.has_intent());
        assert_eq!(nuun.methods(), [METHOD]);
    }

    #[test]
    fn a_refusal_forgets_the_attempt_only_if_nuun_never_kept_it() {
        for (is_kept, stays) in [(false, false), (true, true)] {
            let rig = Rig::new();
            let nuun = FakeNuun::new(move |method, _| match method {
                METHOD => Err(Problem::Refused(Error::new("in_use", "Está en un plan."))),
                _ if is_kept => Err(Problem::Refused(Error::new("busy", "Ocupada."))),
                _ => Ok(json!([{"request": {"operation_id": "otra"}}])),
            });
            let error = rig.run(&nuun, "nuevo").unwrap_err();
            assert_eq!(error.code, "in_use");
            assert!(error.message.starts_with("Está en un plan. Operación: "));
            assert_eq!(rig.has_intent(), stays);
            assert!(rig.bundle.is_dir());
        }
    }

    #[test]
    fn an_attempt_without_answer_goes_on_with_the_same_operation() {
        let rig = Rig::new();
        let lost = FakeNuun::new(|_, _| Err(Problem::Unknown(failed("No respondió."))));
        assert_eq!(rig.run(&lost, "nuevo").unwrap_err().code, nuun_code::FAILED);
        assert!(rig.has_intent());
        // Another change has to wait for that one.
        assert_eq!(rig.run(&lost, "otro").unwrap_err().code, code::PENDING);

        let nuun = FakeNuun::new(|_, params| Ok(change(params)));
        rig.run(&nuun, "nuevo").unwrap();
        let operation = |nuun: &FakeNuun| nuun.asked.lock().unwrap()[0].1["operation_id"].clone();
        assert_eq!(operation(&nuun), operation(&lost));
        assert!(!rig.has_intent());
    }

    #[test]
    fn a_confirmation_that_is_not_true_keeps_the_attempt() {
        type Lie = fn(&mut Value);
        let lies: [(Lie, &str); 4] = [
            (
                |answer| answer["state"] = json!("pending"),
                code::COORDINATOR_UNKNOWN,
            ),
            (
                |answer| answer["result"]["operation_id"] = json!("otra"),
                code::COORDINATOR_UNKNOWN,
            ),
            (
                |answer| answer["result"]["manifest_sha256"] = json!("0"),
                code::REVISION_MISMATCH,
            ),
            (
                |answer| answer["result"]["path"] = json!(std::env::temp_dir().join("x.stalker")),
                code::UNSAFE_PATH,
            ),
        ];
        for (lie, expected) in lies {
            let rig = Rig::new();
            let nuun = FakeNuun::new(move |_, params| {
                let mut answer = change(params);
                lie(&mut answer);
                Ok(answer)
            });
            assert_eq!(rig.run(&nuun, "nuevo").unwrap_err().code, expected);
            assert!(rig.has_intent());
        }
    }

    #[test]
    fn a_nuun_without_the_method_leaves_nothing_behind() {
        let rig = Rig::new();
        let nuun = FakeNuun::new(|_, _| Ok(Value::Null)).with_info(json!({"ported": []}));
        assert_eq!(
            rig.run(&nuun, "nuevo").unwrap_err().code,
            code::NOT_SUPPORTED
        );
        assert!(!rig.state().exists());
        assert!(nuun.methods().is_empty());
    }
}
