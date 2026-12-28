//! A background by its name: `black`, `white`, `#rrggbb`, or a picture of the folder of backgrounds.

use std::path::{Path, PathBuf};

const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
/// What a picture may be called when the scene leaves its extension out.
const EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "bmp"];

/// The color it names. `None` for any other name.
pub(crate) fn color(id: &str) -> Option<[f32; 4]> {
    match id {
        "black" => return Some(BLACK),
        "white" => return Some(WHITE),
        _ => {}
    }
    let digits = id.strip_prefix('#').filter(|digits| {
        digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
    })?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let channel = |shift: u32| ((value >> shift) & 0xFF) as f32 / 255.0;
    Some([channel(16), channel(8), channel(0), 1.0])
}

/// What to paint while there is no picture: a name nobody knows is black, as on the Mac.
pub(crate) fn color_or_black(id: &str) -> [f32; 4] {
    color(id).unwrap_or(BLACK)
}

/// The file of a picture, by its name with or without extension. Never one outside the folder.
pub(crate) fn picture(folder: &Path, id: &str) -> Option<PathBuf> {
    let is_a_name = !id.is_empty() && id != "." && id != ".." && !id.contains(['/', '\\', ':']);
    if !is_a_name || color(id).is_some() {
        return None;
    }
    let exact = folder.join(id);
    if exact.is_file() {
        return Some(exact);
    }
    EXTENSIONS
        .iter()
        .map(|extension| folder.join(format!("{id}.{extension}")))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_can_be_a_color() {
        assert_eq!(color("black"), Some([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(color("white"), Some([1.0, 1.0, 1.0, 1.0]));
        assert_eq!(color("#ff0000"), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(color("#0000FF"), Some([0.0, 0.0, 1.0, 1.0]));
        for other in ["", "#fff", "#gg0000", "#+12345", "ff0000", "oficina"] {
            assert_eq!(color(other), None, "{other}");
            assert_eq!(color_or_black(other), [0.0, 0.0, 0.0, 1.0]);
        }
    }

    #[test]
    fn a_picture_is_found_only_in_its_folder() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("fondos");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("oficina.jpg"), b"").unwrap();
        std::fs::write(root.path().join("fuera.png"), b"").unwrap();
        let office = folder.join("oficina.jpg");
        assert_eq!(picture(&folder, "oficina"), Some(office.clone()));
        assert_eq!(picture(&folder, "oficina.jpg"), Some(office));
        for other in [
            "../fuera",
            "..\\fuera.png",
            "",
            ".",
            "..",
            "black",
            "C:x",
            "casa",
        ] {
            assert_eq!(picture(&folder, other), None, "{other}");
        }
    }
}
