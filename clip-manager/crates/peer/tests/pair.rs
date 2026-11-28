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
    let ip = std::net::Ipv4Addr::LOCALHOST;
    let port = env::var("SPLICE_TEST_DISCOVERY")?.parse()?;
    assert!(splice_peer::discover_at(ip, (ip, port))?
        .iter()
        .any(|(addr, _)| *addr == ip));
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
    let udp = std::net::UdpSocket::bind(("127.0.0.1", 0))?;
    let port = udp.local_addr()?.port();
    std::thread::spawn(move || {
        splice_peer::reply(udp, |ip, name| ip.is_loopback() && !name.is_empty())
    });
    for first in [true, false] {
        let mut child = Command::new(env::current_exe()?)
            .args(["--exact", "peer_process"])
            .env("SPLICE_TEST_PEER", listener.local_addr()?.to_string())
            .env("SPLICE_TEST_DIR", &other)
            .env("SPLICE_TEST_DISCOVERY", port.to_string())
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

#[test]
fn one_decline_leaves_both_devices_untrusted() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let a = temp.path().join("main");
    let b = temp.path().join("companion");
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let addr = listener.local_addr()?;
    std::thread::scope(|scope| -> Result<()> {
        let other = scope.spawn(|| -> Result<()> {
            let (socket, _) = listener.accept()?;
            assert!(splice_peer::pair(socket, &a, false, |_| false).is_err());
            Ok(())
        });
        assert!(splice_peer::pair(TcpStream::connect(addr)?, &b, true, |_| true).is_err());
        other.join().expect("Pairing responder panicked")
    })?;
    assert!(!a.join("trusted.peer").exists());
    assert!(!b.join("trusted.peer").exists());
    Ok(())
}

#[test]
fn large_messages_arrive_whole() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let addr = listener.local_addr()?;
    let sizes = [0usize, 1, 59_999, 60_000, 60_001, 1_500_000];
    std::thread::scope(|scope| -> Result<()> {
        let server = temp.path().join("server");
        let echo = scope.spawn(move || -> Result<()> {
            let (socket, _) = listener.accept()?;
            let mut channel = splice_peer::pair(socket, &server, false, |_| true)?;
            for _ in sizes {
                let data = channel.receive_large(2_000_000)?;
                channel.send_large(&data)?;
            }
            Ok(())
        });
        let client = temp.path().join("client");
        let mut channel = splice_peer::pair(TcpStream::connect(addr)?, &client, true, |_| true)?;
        for size in sizes {
            let data: Vec<u8> = (0..size).map(|n| (n % 251) as u8).collect();
            channel.send_large(&data)?;
            assert_eq!(channel.receive_large(2_000_000)?, data);
        }
        echo.join().expect("echo")?;
        Ok(())
    })
}
