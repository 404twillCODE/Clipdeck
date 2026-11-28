use anyhow::{ensure, Result};
use std::{fs, path::Path};

pub fn migrate(parent: &Path) -> Result<()> {
    let old = parent.join("dev.404twill.clipmanager");
    let new_dir = parent.join("dev.404twill.splicewren");
    let pending = parent.join("dev.404twill.splicewren.migrating");
    if !old.exists() && !pending.exists() {
        return Ok(());
    }
    if old.exists() {
        ensure!(
            !pending.exists(),
            "Close both apps before resuming migration"
        );
        if !new_dir.exists() {
            fs::rename(old, new_dir)?;
            return Ok(());
        }
        for entry in fs::read_dir(&old)? {
            let name = entry?.file_name();
            if name != "EBWebView" {
                ensure!(!new_dir.join(&name).exists(), "Both application folders have data; close both apps and review their contents before migration");
            }
        }
        fs::rename(&old, &pending)?;
    }
    fs::create_dir_all(&new_dir)?;
    for entry in fs::read_dir(&pending)? {
        let entry = entry?;
        let dest = new_dir.join(entry.file_name());
        if entry.file_name() == "EBWebView" && dest.exists() {
            continue;
        }
        ensure!(
            !dest.exists(),
            "Migration destination exists: {}",
            dest.display()
        );
        fs::rename(entry.path(), dest)?;
    }
    if fs::read_dir(&pending)?.next().is_none() {
        fs::remove_dir(pending)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_files_and_repeats_safely() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let old = temp.path().join("dev.404twill.clipmanager");
        fs::create_dir(&old)?;
        fs::write(old.join("settings.json"), b"sample")?;
        migrate(temp.path())?;
        migrate(temp.path())?;
        assert_eq!(
            fs::read(temp.path().join("dev.404twill.splicewren/settings.json"))?,
            b"sample"
        );
        Ok(())
    }
}
