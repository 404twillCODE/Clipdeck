//! One app, two jobs: this computer either keeps the clips or watches them. Asked once,
//! and worked out for people who already had the app set up.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Library,
    Viewer,
}
impl Role {
    pub fn word(self) -> &'static str {
        match self {
            Role::Library => "library",
            Role::Viewer => "viewer",
        }
    }
    pub fn parse(word: &str) -> Option<Role> {
        match word.trim() {
            "library" => Some(Role::Library),
            "viewer" => Some(Role::Viewer),
            _ => None,
        }
    }
}

static CHOSEN: AtomicBool = AtomicBool::new(false);

/// Until someone chooses, closing the window quits instead of staying in the tray.
pub fn chosen() -> bool {
    CHOSEN.load(Ordering::Relaxed)
}
pub fn mark_chosen() {
    CHOSEN.store(true, Ordering::Relaxed);
}

pub fn load(data: &Path) -> Option<Role> {
    Role::parse(&fs::read_to_string(data.join("role.txt")).ok()?)
}
pub fn save(data: &Path, role: Role) -> Result<()> {
    fs::create_dir_all(data)?;
    fs::write(data.join("role.txt"), role.word())?;
    Ok(())
}

/// The saved choice, or what an earlier installation shows this computer was doing.
/// `parent` holds the app data folders, including the old companion's.
pub fn decide(data: &Path, parent: &Path) -> Result<Option<Role>> {
    if let Some(role) = load(data) {
        return Ok(Some(role));
    }
    let found = infer(data, parent)?;
    if let Some(role) = found {
        save(data, role)?;
    }
    Ok(found)
}

fn infer(data: &Path, parent: &Path) -> Result<Option<Role>> {
    let settings = clip_core::settings::load(data);
    if settings["source"].is_string() && settings["library"].is_string() {
        return Ok(Some(Role::Library));
    }
    let peer = data.join("peer");
    if peer.join("library-address.txt").is_file() {
        return Ok(Some(Role::Viewer));
    }
    // The separate companion app of earlier versions. Its files are copied, not moved,
    // so nothing is lost if this goes wrong.
    for name in [
        "dev.404twill.clipdeck.companion",
        "dev.404twill.splicewren.companion",
    ] {
        let old = parent.join(name);
        if !old.join("trusted.peer").is_file() || !old.join("identity.key").is_file() {
            continue;
        }
        fs::create_dir_all(&peer)?;
        for (from, to) in [
            ("identity.key", "identity.key"),
            ("trusted.peer", "trusted.peer"),
            ("streaming-pc.txt", "library-address.txt"),
        ] {
            // The pairing and the identity it was made with must stay together.
            if old.join(from).is_file() {
                fs::copy(old.join(from), peer.join(to))?;
            }
        }
        return Ok(Some(Role::Viewer));
    }
    if peer.join(clip_peer::TRUSTED).is_dir() || peer.join("trusted.peer").is_file() {
        return Ok(Some(Role::Library));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_computer_is_asked_and_the_answer_is_kept() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path().join("dev.404twill.clipdeck");
        assert_eq!(decide(&data, temp.path())?, None);
        save(&data, Role::Viewer)?;
        assert_eq!(decide(&data, temp.path())?, Some(Role::Viewer));
        Ok(())
    }

    #[test]
    fn an_old_companion_becomes_a_viewer_with_its_pairing() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let old = temp.path().join("dev.404twill.splicewren.companion");
        fs::create_dir_all(&old)?;
        for name in ["identity.key", "trusted.peer", "streaming-pc.txt"] {
            fs::write(old.join(name), name)?;
        }
        let data = temp.path().join("dev.404twill.clipdeck");
        assert_eq!(decide(&data, temp.path())?, Some(Role::Viewer));
        assert_eq!(
            fs::read_to_string(data.join("peer/library-address.txt"))?,
            "streaming-pc.txt"
        );
        assert!(
            old.join("trusted.peer").is_file(),
            "the original is untouched"
        );
        Ok(())
    }

    #[test]
    fn a_set_up_library_stays_a_library() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path().join("dev.404twill.clipdeck");
        fs::create_dir_all(&data)?;
        clip_core::settings::save(
            &data,
            &serde_json::json!({"source": "a", "library": "b", "options": {}}),
        )?;
        assert_eq!(decide(&data, temp.path())?, Some(Role::Library));
        Ok(())
    }
}
