use serde_json::Value;
use std::{os::windows::process::CommandExt, path::Path};
pub fn metadata(probe: &Path, p: &Path) -> Value {
    std::process::Command::new(probe)
        .creation_flags(0x08000000)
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
