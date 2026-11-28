use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
pub fn subscribe(
    paths: &[PathBuf],
    recursive: bool,
    changed: impl Fn() + Send + 'static,
) -> notify::Result<RecommendedWatcher> {
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.is_ok_and(|e| {
            !matches!(e.kind, EventKind::Access(_))
                && e.paths.iter().any(|p| {
                    !p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with(".clip-manager-"))
                })
        }) {
            changed();
        }
    })?;
    let mode = if recursive {
        RecursiveMode::Recursive
    } else {
        RecursiveMode::NonRecursive
    };
    for path in paths {
        watcher.watch(path, mode)?;
    }
    Ok(watcher)
}
