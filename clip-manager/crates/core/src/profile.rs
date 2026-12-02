use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub recursive: bool,
    pub move_files: bool,
    pub full_hash: bool,
    pub classify: bool,
    /// Each game gets its own folder inside the day's folder.
    pub game_folders: bool,
    pub clip_seconds: u32,
    pub template: String,
    pub vault: String,
    pub rules: Vec<Rule>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub name: String,
    #[serde(default)]
    pub keywords: String,
    #[serde(default = "enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub destination: String,
    /// Also take videos that are taller than they are wide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tall: Option<bool>,
}
impl Rule {
    pub fn takes_tall(&self) -> bool {
        // Setups saved before this choice existed relied on the category name.
        self.tall.unwrap_or(self.name == "Vertical clips")
    }
}
fn enabled() -> bool {
    true
}
impl Default for Options {
    fn default() -> Self {
        Self {
            recursive: false,
            move_files: false,
            full_hash: false,
            classify: true,
            game_folders: false,
            clip_seconds: 180,
            template: "{n:3}".into(),
            vault: String::new(),
            rules: Vec::new(),
            extra: Default::default(),
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub sources: Vec<PathBuf>,
    pub library: PathBuf,
    pub options: Options,
}
pub fn valid_label(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or("").to_uppercase();
    !s.is_empty()
        && s.len() < 200
        && !s.ends_with([' ', '.'])
        && !s
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}
impl Profile {
    pub fn parse(sources: &str, library: &str, options: &str) -> Result<Self> {
        let options: Options = serde_json::from_str(options).context("Invalid options JSON")?;
        let existing = |s: &str| -> Result<PathBuf> {
            let p = Path::new(s);
            ensure!(
                p.is_absolute() && p.is_dir(),
                "Choose an existing absolute folder: {s}"
            );
            Ok(p.canonicalize()?)
        };
        let library = existing(library)?;
        let mut sources_out: Vec<PathBuf> = Vec::new();
        for s in sources.lines().map(str::trim).filter(|s| !s.is_empty()) {
            let p = existing(s)?;
            for other in &sources_out {
                super::separate(&p, other)?;
            }
            sources_out.push(p);
        }
        ensure!(!sources_out.is_empty(), "Enter a capture folder");
        ensure!(
            options.clip_seconds > 0,
            "Clip duration threshold must be positive"
        );
        let example = expand(
            &options.template,
            "Game",
            "Clips",
            "Clip",
            "2026-01-01",
            "12-30-00",
        );
        ensure!(
            valid_label(&example.replace("{n:3}", "001"))
                && !example.replace("{n:3}", "").contains(['{', '}'])
                && example.matches("{n:3}").count() <= 1,
            "Invalid filename template"
        );
        // Folders that receive files directly. Dated layouts add a subfolder first.
        let mut outputs = Vec::new();
        if !options.vault.is_empty() {
            outputs.push(existing(&options.vault)?);
        }
        for rule in &options.rules {
            ensure!(valid_label(&rule.name), "Invalid rule category");
            if rule.destination.is_empty() {
                continue;
            }
            let wanted = Path::new(&rule.destination);
            // A folder that does not exist yet is created when the first video arrives.
            if wanted.exists() {
                outputs.push(existing(&rule.destination)?);
            } else {
                ensure!(
                    wanted.is_absolute()
                        && !wanted
                            .components()
                            .any(|c| c == std::path::Component::ParentDir),
                    "Choose a full folder path: {}",
                    rule.destination
                );
            }
        }
        for s in &sources_out {
            // Files always go into a folder below the library, never into it.
            if options.recursive {
                super::separate(s, &library)?;
            }
            for output in &outputs {
                super::output_allowed(s, output, options.recursive)?;
            }
        }
        Ok(Self {
            sources: sources_out,
            library,
            options,
        })
    }
    pub fn files(&self) -> Result<Vec<PathBuf>> {
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt;
        let mut dirs = self.sources.clone();
        let mut files = Vec::new();
        while let Some(d) = dirs.pop() {
            for e in fs::read_dir(d)? {
                let e = e?;
                let m = e.metadata()?;
                #[cfg(windows)]
                if m.file_attributes() & 0x400 != 0 {
                    continue;
                }
                // Links are skipped as Windows skips reparse points, and so are Finder's
                // `._` companions on USB drives.
                #[cfg(unix)]
                if e.file_type()?.is_symlink() || super::posix::apple_double(&e.path()) {
                    continue;
                }
                if self.options.recursive && m.is_dir() {
                    dirs.push(e.path())
                } else if m.is_file() && super::video(&e.path()) {
                    files.push(e.path())
                }
            }
        }
        files.sort();
        Ok(files)
    }
}
pub fn expand(
    template: &str,
    game: &str,
    category: &str,
    original: &str,
    date: &str,
    time: &str,
) -> String {
    template
        .replace("{game}", game)
        .replace("{category}", category)
        .replace("{original}", original)
        .replace("{date}", date)
        .replace("{time}", time)
}
pub fn category(
    opts: &Options,
    name: &str,
    width: u64,
    height: u64,
    duration: f64,
) -> (String, Option<PathBuf>) {
    let lower = name.to_lowercase();
    let words = |r: &Rule| {
        r.keywords
            .split(',')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
    };
    let enabled = || opts.rules.iter().filter(|r| r.enabled);
    // Tall videos first, then filename words in order, then the category for leftovers.
    let chosen = enabled()
        .find(|r| height > width && r.takes_tall())
        .or_else(|| enabled().find(|r| words(r).iter().any(|word| lower.contains(word))))
        .or_else(|| enabled().find(|r| words(r).is_empty() && !r.takes_tall()));
    if let Some(r) = chosen {
        return (
            r.name.clone(),
            (!r.destination.is_empty()).then(|| PathBuf::from(&r.destination)),
        );
    }
    let cat = if height > width || lower.contains("vertical") {
        "Vertical clips"
    } else if lower.contains("replay")
        || [
            "highlight",
            "instant replay",
            "gameclip",
            "medalclip",
            "-clip-",
            "outplayed",
            "backtrack",
        ]
        .iter()
        .any(|token| lower.contains(token))
        || (duration > 0.0 && duration <= opts.clip_seconds as f64)
    {
        "Clips"
    } else {
        "Recordings"
    };
    (cat.into(), None)
}
