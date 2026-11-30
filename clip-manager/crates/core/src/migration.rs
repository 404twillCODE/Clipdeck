//! Move saved data forward when the app's name, and so its data folder, changes.
use anyhow::Result;
use std::{fs, path::Path};

/// The browser cache. It is rebuilt on its own, so it never blocks a move.
const CACHE: &str = "EBWebView";

/// The app on the PC that holds the library.
pub fn migrate(parent: &Path) -> Result<()> {
    step(
        parent,
        "dev.404twill.clipmanager",
        "dev.404twill.splicewren",
    )?;
    step(parent, "dev.404twill.splicewren", "dev.404twill.clipdeck")
}

/// The viewing app, which keeps its pairing here.
pub fn migrate_companion(parent: &Path) -> Result<()> {
    step(
        parent,
        "dev.404twill.splicewren.companion",
        "dev.404twill.clipdeck.companion",
    )
}

fn only_cache(dir: &Path) -> Result<bool> {
    for entry in fs::read_dir(dir)? {
        if entry?.file_name() != CACHE {
            return Ok(false);
        }
    }
    Ok(true)
}

fn step(parent: &Path, from: &str, to: &str) -> Result<()> {
    let new_dir = parent.join(to);
    // Earlier versions could stop part way, leaving the rest in this folder.
    move_into(&parent.join(format!("{to}.migrating")), &new_dir)?;
    move_into(&parent.join(from), &new_dir)
}

/// Moves one entry at a time, so a move that stops part way carries on at the
/// next start. An error here stops the app on purpose: starting on half a
/// library would create a new, empty one beside the rest.
fn move_into(source: &Path, new_dir: &Path) -> Result<()> {
    if !source.is_dir() {
        return Ok(());
    }
    if only_cache(source)? {
        // Nothing worth moving, and a locked cache must not stop the app.
        let _ = fs::remove_dir_all(source);
        return Ok(());
    }
    if !new_dir.exists() {
        fs::rename(source, new_dir)?;
        return Ok(());
    }
    for entry in fs::read_dir(source)? {
        let name = entry?.file_name();
        if name != CACHE && new_dir.join(&name).exists() {
            // Both hold data, such as after the old app was opened again.
            // The current folder wins and the old one is left untouched.
            return Ok(());
        }
    }
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let dest = new_dir.join(entry.file_name());
        if !dest.exists() {
            fs::rename(entry.path(), dest)?;
        }
    }
    if only_cache(source)? {
        let _ = fs::remove_dir_all(source);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(parent: &Path, folder: &str, name: &str) -> Result<()> {
        fs::create_dir_all(parent.join(folder))?;
        fs::write(parent.join(folder).join(name), b"sample")?;
        Ok(())
    }

    fn arrived(parent: &Path, folder: &str, name: &str) -> bool {
        fs::read(parent.join(folder).join(name)).is_ok_and(|b| b == b"sample")
    }

    #[test]
    fn preserves_files_and_repeats_safely() -> Result<()> {
        for from in ["dev.404twill.clipmanager", "dev.404twill.splicewren"] {
            let temp = tempfile::tempdir()?;
            put(temp.path(), from, "settings.json")?;
            migrate(temp.path())?;
            migrate(temp.path())?;
            assert!(arrived(
                temp.path(),
                "dev.404twill.clipdeck",
                "settings.json"
            ));
        }
        Ok(())
    }

    #[test]
    fn merges_past_caches_on_every_later_start() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let p = temp.path();
        // The window creates the new folder before the move runs, and an
        // earlier move left its cache behind.
        put(p, "dev.404twill.splicewren", "settings.json")?;
        fs::create_dir_all(p.join("dev.404twill.splicewren").join(CACHE))?;
        fs::create_dir_all(p.join("dev.404twill.splicewren.migrating").join(CACHE))?;
        fs::create_dir_all(p.join("dev.404twill.clipdeck").join(CACHE))?;
        for _ in 0..3 {
            migrate(p)?;
        }
        assert!(arrived(p, "dev.404twill.clipdeck", "settings.json"));
        assert!(!p.join("dev.404twill.clipdeck.migrating").exists());
        assert!(!p.join("dev.404twill.splicewren").exists());
        Ok(())
    }

    #[test]
    fn keeps_the_pairing_of_the_viewing_app() -> Result<()> {
        let temp = tempfile::tempdir()?;
        put(
            temp.path(),
            "dev.404twill.splicewren.companion",
            "trusted.peer",
        )?;
        fs::create_dir_all(
            temp.path()
                .join("dev.404twill.clipdeck.companion")
                .join(CACHE),
        )?;
        migrate_companion(temp.path())?;
        assert!(arrived(
            temp.path(),
            "dev.404twill.clipdeck.companion",
            "trusted.peer"
        ));
        Ok(())
    }

    #[test]
    fn an_old_app_opened_again_never_blocks_or_overwrites() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let p = temp.path();
        put(p, "dev.404twill.clipdeck", "library.sqlite")?;
        fs::create_dir_all(p.join("dev.404twill.splicewren"))?;
        fs::write(p.join("dev.404twill.splicewren/library.sqlite"), b"empty")?;
        migrate(p)?;
        migrate(p)?;
        assert!(arrived(p, "dev.404twill.clipdeck", "library.sqlite"));
        assert!(p.join("dev.404twill.splicewren/library.sqlite").exists());
        Ok(())
    }

    #[test]
    fn finishes_a_move_that_stopped_part_way() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let p = temp.path();
        put(p, "dev.404twill.clipdeck", "settings.json")?;
        put(p, "dev.404twill.clipdeck.migrating", "library.sqlite")?;
        put(p, "dev.404twill.splicewren", "activity.log")?;
        fs::create_dir_all(p.join("dev.404twill.splicewren.migrating").join(CACHE))?;
        migrate(p)?;
        for name in ["settings.json", "library.sqlite", "activity.log"] {
            assert!(arrived(p, "dev.404twill.clipdeck", name), "{name}");
        }
        Ok(())
    }
}
