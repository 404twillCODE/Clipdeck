use anyhow::Result;
use std::{
    env, fs,
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::Command,
};
#[test]
fn peer_process() -> Result<()> {
    let Some(addr) = env::var_os("CLIPDECK_TEST_PEER") else {
        return Ok(());
    };
    let ip = std::net::Ipv4Addr::LOCALHOST;
    let port = env::var("CLIPDECK_TEST_DISCOVERY")?.parse()?;
    assert!(clip_peer::discover_at(ip, (ip, port))?
        .iter()
        .any(|(addr, _)| *addr == ip));
    let dir = PathBuf::from(env::var_os("CLIPDECK_TEST_DIR").unwrap());
    let mut peer = clip_peer::pair(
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
        clip_peer::reply(udp, |ip, name| ip.is_loopback() && !name.is_empty())
    });
    for first in [true, false] {
        let mut child = Command::new(env::current_exe()?)
            .args(["--exact", "peer_process"])
            .env("CLIPDECK_TEST_PEER", listener.local_addr()?.to_string())
            .env("CLIPDECK_TEST_DIR", &other)
            .env("CLIPDECK_TEST_DISCOVERY", port.to_string())
            .spawn()?;
        let (socket, _) = listener.accept()?;
        let mut displayed = None;
        let mut session = clip_peer::pair(socket, &local, false, |code| {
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
            assert!(clip_peer::pair(socket, &a, false, |_| false).is_err());
            Ok(())
        });
        assert!(clip_peer::pair(TcpStream::connect(addr)?, &b, true, |_| true).is_err());
        other.join().expect("Pairing responder panicked")
    })?;
    assert!(!a.join(clip_peer::TRUSTED).exists());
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
            let mut channel = clip_peer::pair(socket, &server, false, |_| true)?;
            for _ in sizes {
                let data = channel.receive_large(2_000_000)?;
                channel.send_large(&data)?;
            }
            Ok(())
        });
        let client = temp.path().join("client");
        let mut channel = clip_peer::pair(TcpStream::connect(addr)?, &client, true, |_| true)?;
        for size in sizes {
            let data: Vec<u8> = (0..size).map(|n| (n % 251) as u8).collect();
            channel.send_large(&data)?;
            assert_eq!(channel.receive_large(2_000_000)?, data);
        }
        echo.join().expect("echo")?;
        Ok(())
    })
}

#[test]
fn any_number_of_computers_can_be_trusted() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let server = temp.path().join("server");
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let addr = listener.local_addr()?;
    std::thread::scope(|scope| -> Result<()> {
        let accepting = scope.spawn(|| -> Result<Vec<bool>> {
            let mut asked = Vec::new();
            for _ in 0..4 {
                let (socket, _) = listener.accept()?;
                let mut question = false;
                clip_peer::pair(socket, &server, false, |_| {
                    question = true;
                    true
                })?;
                asked.push(question);
            }
            Ok(asked)
        });
        // Two computers, each coming back a second time.
        for client in ["gaming", "laptop", "gaming", "laptop"] {
            clip_peer::pair(
                TcpStream::connect(addr)?,
                &temp.path().join(client),
                true,
                |_| true,
            )?;
        }
        let asked = accepting.join().expect("server")?;
        assert_eq!(asked, [true, true, false, false]);
        Ok(())
    })?;
    assert_eq!(fs::read_dir(server.join(clip_peer::TRUSTED))?.count(), 2);
    Ok(())
}

#[test]
fn an_earlier_single_pairing_is_kept() -> Result<()> {
    let temp = tempfile::tempdir()?;
    fs::write(temp.path().join("trusted.peer"), [0xab, 0x01])?;
    clip_peer::adopt_single_pairing(temp.path())?;
    clip_peer::adopt_single_pairing(temp.path())?;
    assert!(temp.path().join(clip_peer::TRUSTED).join("ab01").is_file());
    Ok(())
}

/// Versions up to 1.0.2 start PowerShell before answering, which takes seconds.
#[test]
fn a_slow_answer_is_still_found() -> Result<()> {
    let ip = std::net::Ipv4Addr::LOCALHOST;
    let udp = std::net::UdpSocket::bind((ip, 0))?;
    let port = udp.local_addr()?.port();
    std::thread::spawn(move || {
        clip_peer::reply(udp, |_, _| {
            std::thread::sleep(std::time::Duration::from_millis(2500));
            true
        })
    });
    assert_eq!(clip_peer::discover_at(ip, (ip, port))?.len(), 1);
    Ok(())
}

/// Prints what Windows is asked for; run with --nocapture to compare with the PC's settings.
#[test]
fn private_networks_are_read_quickly() -> Result<()> {
    let started = std::time::Instant::now();
    let found = clip_peer::private_addresses()?;
    println!("private addresses {found:?} in {:?}", started.elapsed());
    assert!(found.iter().all(|ip| !ip.is_loopback()));
    Ok(())
}
