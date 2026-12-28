//! What the command line asks for.

use std::path::PathBuf;
use std::time::Duration;

const USAGE: &str = "\
Uso:
  stalker-engine backup <sesion.stalker> <salida.mp4>       pantalla + audio de la computadora (sin recodificar)
  stalker-engine voice <sesion.stalker> <salida.wav>        voz alineada al t=0 de screen.mp4
  stalker-engine highlights <sesion.stalker> <salida.json>  atajos, comandos y clics desde events.ndjson
  stalker-engine inspect <sesion.stalker>                   tamaños y formatos reales (sólo lectura)
  stalker-engine info <sesion.stalker>                      resumen del manifest
  stalker-engine record [--preset NOMBRE] [--seconds N] [--output CARPETA]
                                                            graba sin interfaz; Ctrl+C detiene y guarda
  stalker-engine serve                                      motor de la app, por su tubería
  stalker-engine retitle <sesion> <proyecto> <pais> --confirm-no-external-consumers
  stalker-engine nuun-retitle capabilities|status|apply --json
                                                            protocolo de nüün, JSON por la entrada
  stalker-engine archived <carpeta>                         copias verificadas; liberar desde nüün o la app
  stalker-engine notes classify [--dry-run]                 etiqueta las notas por cómo empiezan (local, sin modelo)
  stalker-engine notes digest [--since 1d|2026-12-14] [--tag x] [--format md|json]
                                                            las notas por etiqueta (sólo lectura)
";

const RETITLE_USAGE: &str = "\
Uso: stalker-engine retitle SESION PROYECTO PAIS --confirm-no-external-consumers
Confirma apps reiniciadas y ausencia de consumidores externos.
";

const NO_TRASH: &str = "\
La liberación se hace desde nüün con un plan revisado, dependencias y reenlace de Clipper. captures sólo informa del \
archivo; --trash ya no retira originales.
";

#[derive(Debug, PartialEq)]
pub(super) enum Order {
    Session {
        session: PathBuf,
        what: Recovery,
    },
    Classify {
        is_dry_run: bool,
    },
    Digest(DigestOptions),
    Archived(PathBuf),
    Retitle {
        session: PathBuf,
        name: String,
        country: String,
    },
    NuunRetitle {
        action: String,
    },
    Record(RecordOptions),
}

/// What to do with a session.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Recovery {
    Info,
    Inspect,
    Backup(PathBuf),
    Voice(PathBuf),
    Highlights(PathBuf),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct DigestOptions {
    pub since: Option<String>,
    pub tag: Option<String>,
    pub format: Format,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Format {
    #[default]
    Markdown,
    Json,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct RecordOptions {
    /// By name. The one chosen in the app when there is none.
    pub preset: Option<String>,
    /// Until Ctrl+C when there is none.
    pub time: Option<Duration>,
    /// The folder of the sessions. The one of the app when there is none.
    pub output: Option<PathBuf>,
}

/// `Err` is what to say to the person, with its line break.
pub(super) fn parse(arguments: &[String]) -> Result<Order, String> {
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let (session, what) = match arguments[..] {
        ["info", session] => (session, Recovery::Info),
        ["inspect", session] => (session, Recovery::Inspect),
        ["backup", session, output] => (session, Recovery::Backup(output.into())),
        ["voice", session, output] => (session, Recovery::Voice(output.into())),
        ["highlights", session, output] => (session, Recovery::Highlights(output.into())),
        ["notes", "classify"] => return Ok(Order::Classify { is_dry_run: false }),
        ["notes", "classify", "--dry-run"] => return Ok(Order::Classify { is_dry_run: true }),
        ["notes", "digest", ref options @ ..] => return digest(options).map(Order::Digest),
        ["archived", folder] => return Ok(Order::Archived(folder.into())),
        ["archived", _, "--trash"] => return Err(NO_TRASH.to_owned()),
        [
            "retitle",
            session,
            name,
            country,
            "--confirm-no-external-consumers",
        ] => {
            return Ok(Order::Retitle {
                session: session.into(),
                name: name.to_owned(),
                country: country.to_owned(),
            });
        }
        // Alone it gets the general help, as on the Mac.
        ["retitle", _, ..] => return Err(RETITLE_USAGE.to_owned()),
        ["nuun-retitle", action, "--json"] => {
            return Ok(Order::NuunRetitle {
                action: action.to_owned(),
            });
        }
        ["record", ref options @ ..] => return record(options).map(Order::Record),
        _ => return Err(USAGE.to_owned()),
    };
    Ok(Order::Session {
        session: session.into(),
        what,
    })
}

fn digest(arguments: &[&str]) -> Result<DigestOptions, String> {
    let mut options = DigestOptions::default();
    let (pairs, rest) = arguments.as_chunks::<2>();
    if !rest.is_empty() {
        return Err(USAGE.to_owned());
    }
    for [name, value] in pairs {
        match *name {
            "--since" => options.since = Some((*value).to_owned()),
            "--tag" => options.tag = Some((*value).to_owned()),
            "--format" => {
                options.format = match *value {
                    "md" => Format::Markdown,
                    "json" => Format::Json,
                    _ => return Err("--format es md o json.\n".to_owned()),
                }
            }
            _ => return Err(USAGE.to_owned()),
        }
    }
    Ok(options)
}

fn record(arguments: &[&str]) -> Result<RecordOptions, String> {
    let mut options = RecordOptions::default();
    let (pairs, rest) = arguments.as_chunks::<2>();
    if !rest.is_empty() {
        return Err(USAGE.to_owned());
    }
    for [name, value] in pairs {
        match *name {
            "--preset" => options.preset = Some((*value).to_owned()),
            "--output" => options.output = Some(value.into()),
            "--seconds" => options.time = Some(seconds(value)?),
            _ => return Err(USAGE.to_owned()),
        }
    }
    Ok(options)
}

fn seconds(text: &str) -> Result<Duration, String> {
    text.parse::<f64>()
        .ok()
        .filter(|seconds| *seconds > 0.0)
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
        .ok_or_else(|| "--seconds es un número de segundos mayor que cero.\n".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Order, String> {
        let arguments: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse(&arguments)
    }

    #[test]
    fn each_order_takes_exactly_its_arguments() {
        let order = |what| {
            Ok(Order::Session {
                session: "a.stalker".into(),
                what,
            })
        };
        assert_eq!(parsed("info a.stalker"), order(Recovery::Info));
        assert_eq!(parsed("inspect a.stalker"), order(Recovery::Inspect));
        assert_eq!(
            parsed("backup a.stalker b.mp4"),
            order(Recovery::Backup("b.mp4".into()))
        );
        assert_eq!(
            parsed("voice a.stalker b.wav"),
            order(Recovery::Voice("b.wav".into()))
        );
        assert_eq!(
            parsed("highlights a.stalker b.json"),
            order(Recovery::Highlights("b.json".into()))
        );
        for wrong in [
            "",
            "info",
            "info a b",
            "backup a.stalker",
            "voice a b c",
            "otra a",
            "--help",
            "notes",
            "notes classify --tag",
            "notes digest --tag",
            "notes digest --dry-run",
            "archived",
            "archived a --otra",
            "retitle",
            "nuun-retitle status",
            "nuun-retitle status --xml",
        ] {
            assert_eq!(parsed(wrong), Err(USAGE.to_owned()), "{wrong}");
        }
    }

    #[test]
    fn notes_can_be_classified_without_writing() {
        assert_eq!(
            parsed("notes classify"),
            Ok(Order::Classify { is_dry_run: false })
        );
        assert_eq!(
            parsed("notes classify --dry-run"),
            Ok(Order::Classify { is_dry_run: true })
        );
    }

    #[test]
    fn a_recording_takes_its_options_in_any_order() {
        assert_eq!(
            parsed("record"),
            Ok(Order::Record(RecordOptions::default()))
        );
        assert_eq!(
            parsed("record --seconds 2.5 --output D:\\Tomas --preset Clean"),
            Ok(Order::Record(RecordOptions {
                preset: Some("Clean".to_owned()),
                time: Some(Duration::from_millis(2_500)),
                output: Some("D:\\Tomas".into()),
            }))
        );
        assert_eq!(parsed("record --preset"), Err(USAGE.to_owned()));
        assert_eq!(parsed("record --otra 1"), Err(USAGE.to_owned()));
        for wrong in ["0", "-1", "NaN", "inf", "tres"] {
            let error = parsed(&format!("record --seconds {wrong}")).unwrap_err();
            assert!(error.starts_with("--seconds"), "{wrong}");
        }
    }

    #[test]
    fn the_digest_takes_its_options_in_any_order() {
        assert_eq!(
            parsed("notes digest"),
            Ok(Order::Digest(DigestOptions::default()))
        );
        assert_eq!(
            parsed("notes digest --format json --tag tipo: --since 1d"),
            Ok(Order::Digest(DigestOptions {
                since: Some("1d".to_owned()),
                tag: Some("tipo:".to_owned()),
                format: Format::Json,
            }))
        );
        assert_eq!(
            parsed("notes digest --format xml"),
            Err("--format es md o json.\n".to_owned())
        );
    }

    #[test]
    fn a_project_changes_only_when_it_is_confirmed() {
        assert_eq!(
            parsed("retitle a.stalker Demo MX --confirm-no-external-consumers"),
            Ok(Order::Retitle {
                session: "a.stalker".into(),
                name: "Demo".to_owned(),
                country: "MX".to_owned(),
            })
        );
        for wrong in [
            "retitle a.stalker Demo MX",
            "retitle a.stalker Demo MX --otra",
        ] {
            assert_eq!(parsed(wrong), Err(RETITLE_USAGE.to_owned()));
        }
        assert_eq!(
            parsed("nuun-retitle apply --json"),
            Ok(Order::NuunRetitle {
                action: "apply".to_owned()
            })
        );
    }

    #[test]
    fn nothing_is_freed_from_here() {
        assert_eq!(
            parsed("archived C:\\Videos"),
            Ok(Order::Archived("C:\\Videos".into()))
        );
        assert_eq!(
            parsed("archived C:\\Videos --trash"),
            Err(NO_TRASH.to_owned())
        );
    }
}
