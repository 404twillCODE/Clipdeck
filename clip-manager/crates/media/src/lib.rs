use serde_json::Value;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{path::Path, process::Command};

/// The bundled programs' file names: `ffmpeg.exe` on Windows, `ffmpeg` on a Mac.
pub fn program(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

/// Helper programs run out of sight. On Windows that means no console window; a Mac
/// never opens one, so there it changes nothing.
pub trait Quiet {
    fn quiet(&mut self) -> &mut Self;
    /// Out of sight, and below normal priority so playing and recording come first.
    fn gently(&mut self) -> &mut Self;
}
impl Quiet for Command {
    #[cfg(windows)]
    fn quiet(&mut self) -> &mut Self {
        self.creation_flags(0x08000000)
    }
    #[cfg(windows)]
    fn gently(&mut self) -> &mut Self {
        // CREATE_NO_WINDOW and BELOW_NORMAL_PRIORITY_CLASS.
        self.creation_flags(0x0800_0000 | 0x0000_4000)
    }
    #[cfg(not(windows))]
    fn quiet(&mut self) -> &mut Self {
        self
    }
    #[cfg(not(windows))]
    fn gently(&mut self) -> &mut Self {
        use std::os::unix::process::CommandExt;
        // SAFETY: setpriority is safe to call between fork and exec.
        unsafe {
            self.pre_exec(|| {
                libc::setpriority(libc::PRIO_PROCESS, 0, 10);
                Ok(())
            })
        }
    }
}

pub fn metadata(probe: &Path, p: &Path) -> Value {
    Command::new(probe)
        .quiet()
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,avg_frame_rate:format=duration",
            "-of",
            "json",
        ])
        .arg(p)
        .output()
        .ok()
        .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
        .unwrap_or(Value::Null)
}
pub fn frame_duration(metadata: &Value) -> Option<f64> {
    let rate = metadata["streams"][0]["avg_frame_rate"].as_str()?;
    let (n, d) = rate.split_once('/')?;
    let interval = d.parse::<f64>().ok()? / n.parse::<f64>().ok()?;
    (interval.is_finite() && interval > 0.).then_some(interval)
}
