//! A computer that watches, made from the protocol alone: it pairs with a running Clipdeck
//! that keeps clips (in test mode, on loopback), browses, renames a clip and puts the name
//! back, exactly as a Windows or Mac viewer does. Used by `tests/linux-smoke.sh`.
//!
//!   protocol_check <port> <how many clips the library holds> <folder for this client's own key>
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    net::TcpStream,
    path::PathBuf,
    thread::sleep,
    time::{Duration, Instant},
};

fn ask(chan: &mut clip_peer::Channel, cmd: &str, args: Value) -> Result<Value> {
    chan.send_large(json!({"cmd": cmd, "args": args}).to_string().as_bytes())?;
    loop {
        let reply: Value = serde_json::from_slice(&chan.receive_large(1 << 26)?)?;
        if reply["wait"] == json!(true) {
            continue;
        }
        if let Some(err) = reply["err"].as_str() {
            bail!("{cmd}: {err}");
        }
        return Ok(reply["ok"].clone());
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let port: u16 = args.next().context("port")?.parse()?;
    let want: usize = args.next().context("clip count")?.parse()?;
    let keys = PathBuf::from(args.next().context("key folder")?);
    std::fs::create_dir_all(&keys)?;
    let started = Instant::now();
    let socket = loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(socket) => break socket,
            Err(e) if started.elapsed() < Duration::from_secs(90) => {
                let _ = e;
                sleep(Duration::from_millis(500));
            }
            Err(e) => bail!("The app never listened on port {port}: {e}"),
        }
    };
    let mut chan = clip_peer::pair(socket, &keys, true, |_| true)?;
    chan.write(br#"clipdeck/1 {"name":"protocol-check"}"#)?;
    let welcome: Value = serde_json::from_slice(&chan.read()?)?;
    ensure!(welcome["clipdeck"] == json!(1), "welcome: {welcome}");
    let commands = welcome["commands"].as_array().context("commands")?;
    for needed in ["browse", "info", "manage", "undo"] {
        ensure!(
            commands.iter().any(|c| c == needed),
            "the app does not offer {needed}"
        );
    }
    println!("paired with Clipdeck {}", welcome["version"]);
    // An unknown command is answered, not dropped.
    let unknown = {
        chan.send_large(br#"{"cmd":"no_such_command","args":{}}"#)?;
        serde_json::from_slice::<Value>(&chan.receive_large(1 << 20)?)?
    };
    ensure!(
        unknown["code"] == json!("unsupported"),
        "unknown: {unknown}"
    );
    // The library is indexed shortly after start.
    ensure!(want > 0, "no clips expected");
    let list = loop {
        let list = ask(&mut chan, "browse", json!({"query": "", "view": ""}))?;
        if list.as_array().is_some_and(|l| l.len() == want) {
            break list;
        }
        ensure!(
            started.elapsed() < Duration::from_secs(150),
            "browse never showed {want} clips: {list}"
        );
        sleep(Duration::from_secs(1));
    };
    println!("browse: {want} clips");
    let id = list[0]["id"].as_i64().context("id")?;
    let path = PathBuf::from(list[0]["path"].as_str().context("path")?);
    let info = ask(&mut chan, "info", json!({"id": id}))?;
    ensure!(info["size"].as_u64().is_some_and(|s| s > 0), "info: {info}");
    ask(
        &mut chan,
        "manage",
        json!({"id": id, "action": "rename", "value": "Renamed by the check"}),
    )?;
    let renamed = path.with_file_name("Renamed by the check.mp4");
    ensure!(
        renamed.is_file() && !path.exists(),
        "the file was not renamed"
    );
    println!("rename: ok");
    ask(&mut chan, "undo", json!({}))?;
    ensure!(
        path.is_file() && !renamed.exists(),
        "undo did not put the name back"
    );
    println!("undo: ok");
    // A rename must never replace a file that is already there.
    let other = list
        .get(1)
        .and_then(|l| l["path"].as_str())
        .map(PathBuf::from)
        .filter(|other| other.parent() == path.parent());
    if let Some(other) = other {
        let stem = other
            .file_stem()
            .context("stem")?
            .to_string_lossy()
            .into_owned();
        let clash = ask(
            &mut chan,
            "manage",
            json!({"id": id, "action": "rename", "value": stem}),
        );
        ensure!(
            clash.is_err() && other.is_file() && path.is_file(),
            "a rename replaced a clip"
        );
        println!("rename never replaces: ok");
    }
    Ok(())
}
