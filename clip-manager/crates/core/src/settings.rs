use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};
use tempfile::NamedTempFile;

fn read(path: &Path) -> Option<Value> {
    let value: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    value.is_object().then_some(value)
}
pub fn import(folder: &Path) -> Result<Value> {
    let mut paths = vec![
        folder.join("settings.json"),
        folder.join("settings.last-good.json"),
    ];
    if let Ok(entries) = fs::read_dir(folder.join("Backups")) {
        let mut backups = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect::<Vec<_>>();
        backups.sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
        paths.extend(backups)
    }
    let mut value = paths
        .iter()
        .find_map(|p| read(p))
        .context("No readable legacy settings object")?;
    if value.get("rules").is_none() {
        value["rules"]=Value::Array([("Vertical clips","backtrack","backtrack_folder"),("Clips","replay","replay_folder"),("Recordings","","recording_folder")].into_iter().filter_map(|(name,keywords,key)|Some(json!({"name":name,"keywords":keywords,"destination":value.get(key)?.as_str()?,"enabled":true}))).collect());
    }
    value["legacy_cleanup"] = json!({"short_enabled":value["auto_delete"],"retention_enabled":value["auto_delete_folders"]});
    value["auto_delete"] = false.into();
    value["auto_delete_folders"] = false.into();
    Ok(value)
}
pub fn save(folder: &Path, value: &Value) -> Result<()> {
    ensure!(value.is_object(), "Expected a settings object");
    let bytes = serde_json::to_vec_pretty(value)?;
    for file in ["settings.json", "settings.last-good.json"] {
        let mut stage = NamedTempFile::new_in(folder)?;
        stage.write_all(&bytes)?;
        stage.as_file().sync_all()?;
        stage.persist(folder.join(file))?;
    }
    Ok(())
}
pub fn load(folder: &Path) -> Value {
    read(&folder.join("settings.json"))
        .or_else(|| read(&folder.join("settings.last-good.json")))
        .unwrap_or_else(|| json!({}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_copy_and_preserves_extensions() -> Result<()> {
        let folder = tempfile::tempdir()?;
        fs::write(folder.path().join("settings.json"), "{")?;
        let legacy = include_str!("../fixtures/legacy.json");
        let mut fixture: Value = serde_json::from_str(legacy)?;
        fixture["custom"] = json!([1, 2]);
        fixture["auto_delete"] = true.into();
        fs::write(
            folder.path().join("settings.last-good.json"),
            serde_json::to_vec(&fixture)?,
        )?;
        let result = import(folder.path())?;
        assert_eq!(result["custom"], json!([1, 2]));
        assert_eq!(result["auto_delete"], false);
        Ok(())
    }
}
