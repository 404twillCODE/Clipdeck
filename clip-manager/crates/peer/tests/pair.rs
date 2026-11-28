use anyhow::Result;
use std::{
    env, fs,
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::Command,
};
#[test]
fn peer_process() -> Result<()> {
    let Some(addr) = env::var_os("SPLICE_TEST_PEER") else {
        return Ok(());
    };
    let dir = PathBuf::from(env::var_os("SPLICE_TEST_DIR").unwrap());
    let mut peer = splice_peer::pair(
        TcpStream::connect(addr.to_str().unwrap())?,
        &dir,
        true,
        |code| {
            fs::write(dir.join("displayed"), code).unwrap();
            true
        },
    )?;
    peer.write(b"save")?;
    assert_eq!(peer.read()?, b"received");
    Ok(())
}
#[test]
fn two_processes_confirm_then_reconnect() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let local = tmp.path().join("main");
    let other = tmp.path().join("companion");
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    for first in [true, false] {
        let mut child = Command::new(env::current_exe()?)
            .args(["--exact", "peer_process"])
            .env("SPLICE_TEST_PEER", listener.local_addr()?.to_string())
            .env("SPLICE_TEST_DIR", &other)
            .spawn()?;
        let (socket, _) = listener.accept()?;
        let mut displayed = None;
        let mut session = splice_peer::pair(socket, &local, false, |code| {
            displayed = Some(code.to_owned());
            true
        })?;
        assert_eq!(displayed.is_some(), first);
        if let Some(code) = displayed {
            assert_eq!(fs::read_to_string(other.join("displayed"))?, code);
        }
        assert_eq!(session.read()?, b"save");
        session.write(b"received")?;
        assert!(child.wait()?.success());
    }
    Ok(())
}
