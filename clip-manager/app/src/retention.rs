use super::*;
use rusqlite::Connection;
#[derive(Clone, PartialEq)]
pub struct Candidate {
    id: i64,
    path: PathBuf,
    length: u64,
    changed: std::time::SystemTime,
}
fn candidates(state: &Session, days: u32) -> Result<Vec<Candidate>> {
    ensure!(days > 0, "Retention days must be positive");
    let profile = state
        .preview
        .lock()
        .unwrap()
        .clone()
        .context("Preview your folders first")?;
    let cutoff = std::time::SystemTime::now()
        .checked_sub(Duration::from_secs(86400 * u64::from(days)))
        .context("Invalid retention threshold")?;
    let db = clip_core::open_db(&state.data.join("library.sqlite"))?;
    list(&db, &profile.library, &profile.options.vault, cutoff)
}
fn list(
    db: &Connection,
    root: &Path,
    vault: &str,
    cutoff: std::time::SystemTime,
) -> Result<Vec<Candidate>> {
    let vault = if vault.is_empty() {
        None
    } else {
        Some(Path::new(vault).canonicalize()?)
    };
    let mut q=db.prepare("SELECT id,path FROM clips WHERE favorite=0 AND vault_path IS NULL AND NOT EXISTS(SELECT 1 FROM tags WHERE clips.id=clip_id AND tag='reviewed')")?;
    let mut result = Vec::new();
    for row in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (id, path) = row?;
        let Ok(p) = PathBuf::from(path).canonicalize() else {
            continue;
        };
        if !p.starts_with(root)
            || vault.as_ref().is_some_and(|v| p.starts_with(v))
            || !p.strip_prefix(root).is_ok_and(|inside| {
                inside.components().any(|c| {
                    c.as_os_str()
                        .to_string_lossy()
                        .trim_start_matches('.')
                        .eq_ignore_ascii_case("Recordings")
                })
            })
            || p.components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case("The Vault"))
        {
            continue;
        }
        let m = p.metadata()?;
        if m.modified()? < cutoff {
            result.push(Candidate {
                id,
                path: p,
                length: m.len(),
                changed: m.modified()?,
            })
        }
    }
    Ok(result)
}
#[tauri::command]
pub fn retention(state: State<Session>, days: u32, apply: bool) -> Result<String, String> {
    (|| -> Result<_> {
        let current = candidates(&state, days)?;
        if !apply {
            let text = format!(
                "{} eligible unreviewed recordings.\n{}",
                current.len(),
                current
                    .iter()
                    .map(|c| c.path.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            *state.retention.lock().unwrap() = Some(current);
            return Ok(text);
        }
        let preview = state
            .retention
            .lock()
            .unwrap()
            .take()
            .context("Preview retention first")?;
        ensure!(
            preview == current,
            "Candidates changed. Preview retention again."
        );
        let mut count = 0;
        for c in preview {
            actions::apply(&state.data, &c.path, c.id, "retention", "", "")?;
            count += 1;
        }
        Ok(format!("Recycled {count} recordings."))
    })()
    .map_err(|e| e.to_string())
}
