use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use snow::{Builder, TransportState};
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream, UdpSocket},
    path::Path,
    time::Duration,
};

pub const PORT: u16 = 39741;
/// Largest piece carried in one encrypted packet.
const CHUNK: usize = 60_000;
const PROTOCOL: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const DISCOVER: &str = "Clipdeck discovery 1 ";
#[cfg(windows)]
pub fn local_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows PC".into())
}
/// The Mac's or Linux computer's network name, such as `Toms-MacBook-Pro`, which is already
/// letters, digits and dashes like a Windows computer name.
#[cfg(not(windows))]
pub fn local_name() -> String {
    let mut buffer = [0u8; 256];
    // SAFETY: the buffer is as large as stated and is null-terminated by the system.
    let ok = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } == 0;
    let name = std::ffi::CStr::from_bytes_until_nul(&buffer)
        .ok()
        .filter(|_| ok)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name: String = name
        .trim_end_matches(".local")
        .split('.')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(63)
        .collect();
    if name.is_empty() {
        if cfg!(target_os = "linux") {
            "Linux PC".into()
        } else {
            "Mac".into()
        }
    } else {
        name
    }
}

#[derive(Clone, Copy)]
pub struct Interface {
    pub ip: Ipv4Addr,
    prefix: u32,
}
impl Interface {
    pub fn contains(self, other: Ipv4Addr) -> bool {
        let mask = u32::MAX.checked_shl(32 - self.prefix).unwrap_or(0);
        u32::from(self.ip) & mask == u32::from(other) & mask
    }
}
/// macOS has no Private or Public setting for a network. The closest is the address
/// itself: only home and office addresses (10.x, 172.16-31.x and 192.168.x) are used, so a
/// Mac never offers its library on a café or hotel network that hands out public ones.
#[cfg(not(windows))]
pub fn interfaces() -> Result<Vec<Interface>> {
    let mut found = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: the list is only read while it is alive and freed once below.
    unsafe {
        ensure!(
            libc::getifaddrs(&mut list) == 0,
            "Could not read this computer's networks"
        );
        let mut next = list;
        while let Some(entry) = next.as_ref() {
            next = entry.ifa_next;
            // Container and virtual-machine bridges hand out private addresses too, but no other
            // computer is on them.
            #[cfg(target_os = "linux")]
            {
                let name = std::ffi::CStr::from_ptr(entry.ifa_name).to_string_lossy();
                let bridge = [
                    "docker", "br-", "veth", "virbr", "lxc", "lxd", "podman", "cni", "flannel",
                ]
                .iter()
                .any(|prefix| name.starts_with(prefix));
                if bridge {
                    continue;
                }
            }
            let flags = entry.ifa_flags as i32;
            let up = flags & libc::IFF_UP != 0 && flags & libc::IFF_RUNNING != 0;
            if !up || flags & libc::IFF_LOOPBACK != 0 || flags & libc::IFF_POINTOPOINT != 0 {
                continue;
            }
            let (Some(addr), Some(mask)) = (entry.ifa_addr.as_ref(), entry.ifa_netmask.as_ref())
            else {
                continue;
            };
            if i32::from(addr.sa_family) != libc::AF_INET {
                continue;
            }
            let addr = &*(addr as *const libc::sockaddr).cast::<libc::sockaddr_in>();
            let mask = &*(mask as *const libc::sockaddr).cast::<libc::sockaddr_in>();
            let ip = Ipv4Addr::from(u32::from_be(addr.sin_addr.s_addr));
            let prefix = u32::from_be(mask.sin_addr.s_addr).count_ones();
            if ip.is_private() && prefix > 0 {
                found.push(Interface { ip, prefix });
            }
        }
        libc::freeifaddrs(list);
    }
    Ok(found)
}
/// The IPv4 addresses on networks Windows calls Private. Asked of Windows directly: it takes
/// milliseconds, where starting PowerShell took seconds and made other computers give up.
#[cfg(windows)]
pub fn interfaces() -> Result<Vec<Interface>> {
    // Its own thread, so nothing about the caller's use of COM matters.
    std::thread::spawn(private_networks)
        .join()
        .map_err(|_| anyhow::anyhow!("Could not read Windows network profiles"))?
        .context("Could not read Windows network profiles")
}
#[cfg(windows)]
fn private_networks() -> Result<Vec<Interface>> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let found = private_adapters()
            .and_then(|adapters| addresses(&adapters))
            .map_err(|e| anyhow::anyhow!("{e:#}"));
        CoUninitialize();
        found
    }
}
#[cfg(windows)]
/// The adapters, by identifier, that are on a Private network. Public and domain networks
/// are left out.
unsafe fn private_adapters() -> Result<Vec<String>> {
    use windows::Win32::{
        Networking::NetworkListManager::{
            INetworkListManager, NetworkListManager, NLM_NETWORK_CATEGORY_PRIVATE,
        },
        System::Com::{CoCreateInstance, CLSCTX_ALL},
    };
    let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
    let connections = manager.GetNetworkConnections()?;
    let mut adapters = Vec::new();
    loop {
        let mut next = [None];
        let mut count = 0;
        connections.Next(&mut next, Some(&mut count))?;
        let Some(connection) = next[0].take() else {
            return Ok(adapters);
        };
        // One that is going away mid-question is simply not counted.
        let Ok(network) = connection.GetNetwork() else {
            continue;
        };
        if network.GetCategory().ok() == Some(NLM_NETWORK_CATEGORY_PRIVATE) {
            if let Ok(id) = connection.GetAdapterId() {
                adapters.push(format!("{{{id:?}}}"));
            }
        }
    }
}
#[cfg(windows)]
unsafe fn addresses(adapters: &[String]) -> Result<Vec<Interface>> {
    use windows::Win32::{
        NetworkManagement::IpHelper::{
            GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
            GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
        },
        Networking::WinSock::{AF_INET, SOCKADDR_IN},
    };
    const TOO_SMALL: u32 = 111;
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    // Whole 64 bit words, which keeps the records inside properly aligned.
    let mut buffer;
    let mut tries = 0;
    loop {
        buffer = vec![0u64; size as usize / 8 + 1];
        let result = GetAdaptersAddresses(
            u32::from(AF_INET.0),
            flags,
            None,
            Some(buffer.as_mut_ptr().cast()),
            &mut size,
        );
        tries += 1;
        match result {
            0 => break,
            TOO_SMALL if tries < 4 => continue,
            other => anyhow::bail!("Windows could not list the network adapters ({other})"),
        }
    }
    let mut found = Vec::new();
    let mut adapter = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while let Some(one) = adapter.as_ref() {
        let id = one.AdapterName.to_string().unwrap_or_default();
        if adapters.iter().any(|a| a.eq_ignore_ascii_case(&id)) {
            let mut address = one.FirstUnicastAddress;
            while let Some(entry) = address.as_ref() {
                let raw = entry.Address.lpSockaddr.cast::<SOCKADDR_IN>();
                if let Some(raw) = raw.as_ref().filter(|r| r.sin_family == AF_INET) {
                    let prefix = u32::from(entry.OnLinkPrefixLength);
                    if prefix > 0 && prefix <= 32 {
                        // Already in network order, byte for byte.
                        let octets = raw.sin_addr.S_un.S_addr.to_ne_bytes();
                        found.push(Interface {
                            ip: Ipv4Addr::from(octets),
                            prefix,
                        });
                    }
                }
                address = entry.Next;
            }
        }
        adapter = one.Next;
    }
    Ok(found)
}
pub fn private_addresses() -> Result<Vec<Ipv4Addr>> {
    Ok(interfaces()?.into_iter().map(|i| i.ip).collect())
}
pub fn reply(
    socket: UdpSocket,
    mut found: impl FnMut(std::net::IpAddr, &str) -> bool,
) -> Result<()> {
    loop {
        let mut buf = [0; 256];
        // Windows reports an earlier answer nobody took as a failure here, and an
        // oversized message too. Neither may end discovery for good.
        let Ok((n, peer)) = socket.recv_from(&mut buf) else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        if let Some(name) = std::str::from_utf8(&buf[..n])
            .ok()
            .and_then(|s| s.strip_prefix(DISCOVER))
        {
            let clean: String = name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                .take(63)
                .collect();
            if found(peer.ip(), &clean) {
                let _ = socket.send_to(format!("Clipdeck/1 {}", local_name()).as_bytes(), peer);
            }
        }
    }
}
pub fn discover(ip: Ipv4Addr) -> Result<Vec<(Ipv4Addr, String)>> {
    discover_at(ip, (Ipv4Addr::BROADCAST, PORT))
}
pub fn discover_at(ip: Ipv4Addr, target: (Ipv4Addr, u16)) -> Result<Vec<(Ipv4Addr, String)>> {
    let socket = UdpSocket::bind((ip, 0))?;
    socket.set_broadcast(true)?;
    socket.set_read_timeout(Some(Duration::from_millis(200)))?;
    socket.send_to(format!("{DISCOVER}{}", local_name()).as_bytes(), target)?;
    let start = std::time::Instant::now();
    let mut peers: Vec<(Ipv4Addr, String)> = Vec::new();
    let mut first_answer = None;
    // Versions up to 1.0.2 take a few seconds to answer, so wait for them. Once somebody
    // has answered, give any others a moment and stop.
    while start.elapsed() < Duration::from_secs(5)
        && first_answer.is_none_or(|at: std::time::Instant| at.elapsed() < Duration::from_secs(1))
    {
        let mut data = [0; 256];
        let Ok((size, from)) = socket.recv_from(&mut data) else {
            // Usually nothing yet; a failure that returns at once must not spin.
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        if let std::net::IpAddr::V4(addr) = from.ip() {
            if let Some(name) = std::str::from_utf8(&data[..size])
                .ok()
                .and_then(|s| s.strip_prefix("Clipdeck/1 "))
            {
                first_answer.get_or_insert_with(std::time::Instant::now);
                peers.push((
                    addr,
                    name.chars()
                        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                        .take(63)
                        .collect(),
                ));
            }
        }
    }
    peers.sort();
    peers.dedup();
    Ok(peers)
}
fn persist(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut f = tempfile::NamedTempFile::new_in(dir)?;
    f.write_all(data)?;
    f.as_file().sync_all()?;
    f.persist_noclobber(dir.join(name))?;
    Ok(())
}
fn packet(s: &mut TcpStream) -> Result<Vec<u8>> {
    let mut n = [0; 2];
    s.read_exact(&mut n)?;
    let size = u16::from_be_bytes(n) as usize;
    ensure!(size > 0, "Invalid peer packet");
    let mut buf = vec![0; size];
    s.read_exact(&mut buf)?;
    Ok(buf)
}
fn send(s: &mut TcpStream, data: &[u8]) -> Result<()> {
    s.write_all(&(data.len() as u16).to_be_bytes())?;
    s.write_all(data)?;
    Ok(())
}
pub struct Channel {
    socket: TcpStream,
    noise: TransportState,
    /// The other computer's public key, as hex. It names that computer for good.
    pub remote: String,
}
impl Channel {
    pub fn write(&mut self, data: &[u8]) -> Result<()> {
        let mut b = [0; 2048];
        let n = self.noise.write_message(data, &mut b)?;
        send(&mut self.socket, &b[..n])
    }
    pub fn read(&mut self) -> Result<Vec<u8>> {
        let data = packet(&mut self.socket)?;
        let mut out = vec![0; data.len()];
        let n = self.noise.read_message(&data, &mut out)?;
        Ok(out[..n].to_vec())
    }
    /// Sends data of any size as a run of encrypted packets.
    pub fn send_large(&mut self, data: &[u8]) -> Result<()> {
        let mut plain = vec![0; CHUNK + 1];
        let mut sealed = vec![0; CHUNK + 1 + 16];
        let mut chunks = data.chunks(CHUNK).peekable();
        loop {
            let chunk = chunks.next().unwrap_or_default();
            let more = chunks.peek().is_some();
            plain[0] = u8::from(more);
            plain[1..=chunk.len()].copy_from_slice(chunk);
            let n = self
                .noise
                .write_message(&plain[..=chunk.len()], &mut sealed)?;
            send(&mut self.socket, &sealed[..n])?;
            if !more {
                return Ok(());
            }
        }
    }
    pub fn receive_large(&mut self, limit: usize) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        loop {
            let part = self.read()?;
            let (more, body) = part.split_first().context("Empty peer packet")?;
            ensure!(data.len() + body.len() <= limit, "Peer sent too much data");
            data.extend_from_slice(body);
            if *more == 0 {
                return Ok(data);
            }
        }
    }
    pub fn set_read_timeout(&self, timeout: Duration) -> Result<()> {
        Ok(self.socket.set_read_timeout(Some(timeout))?)
    }
}
/// One file per trusted computer, named by its key.
pub const TRUSTED: &str = "trusted";
/// Computers that were removed, and are refused until allowed again.
pub const REMOVED: &str = "removed";

/// The six digits both screens show. One side commits to its random number before seeing
/// the other's, so nobody sitting in between can steer two connections to the same code.
fn shared_code(chan: &mut Channel, handshake: &[u8], initiator: bool) -> Result<u32> {
    // Fresh randomness from the same source as the keys.
    let random = Builder::new(PROTOCOL.parse()?).generate_keypair()?.private;
    let (from_initiator, from_responder) = if initiator {
        let promise = chan.read()?;
        chan.write(&random)?;
        let revealed = chan.read()?;
        ensure!(
            Sha256::digest(&revealed).as_slice() == promise,
            "The other computer changed its answer"
        );
        (random, revealed)
    } else {
        chan.write(&Sha256::digest(&random))?;
        let theirs = chan.read()?;
        chan.write(&random)?;
        (theirs, random)
    };
    let mixed = Sha256::new()
        .chain_update(handshake)
        .chain_update(from_initiator)
        .chain_update(from_responder)
        .finalize();
    Ok(u32::from_be_bytes(mixed[..4].try_into()?) % 1_000_000)
}

/// Early versions trusted a single computer. Carry that pairing into the set, once.
pub fn adopt_single_pairing(dir: &Path) -> Result<()> {
    if dir.join(TRUSTED).exists() {
        return Ok(());
    }
    let Ok(old) = fs::read(dir.join("trusted.peer")) else {
        return Ok(());
    };
    let name: String = old.iter().map(|b| format!("{b:02x}")).collect();
    persist(&dir.join(TRUSTED), &name, b"{}")?;
    // Left in place it would be mistaken for this computer's own library later.
    let _ = fs::rename(dir.join("trusted.peer"), dir.join("trusted.peer.adopted"));
    Ok(())
}
pub fn pair(
    mut socket: TcpStream,
    dir: &Path,
    initiator: bool,
    approve: impl FnOnce(&str) -> bool,
) -> Result<Channel> {
    // The exchange itself is automatic; only the confirmation waits for a person.
    socket.set_read_timeout(Some(Duration::from_secs(10)))?;
    socket.set_write_timeout(Some(Duration::from_secs(8)))?;
    let builder = Builder::new(PROTOCOL.parse()?);
    let path = dir.join("identity.key");
    if !path.exists() {
        let key = builder.generate_keypair()?;
        persist(dir, "identity.key", &key.private)?;
    }
    let key = fs::read(path)?;
    let builder = builder.local_private_key(&key);
    let mut state = if initiator {
        builder.build_initiator()?
    } else {
        builder.build_responder()?
    };
    let mut buf = [0; 2048];
    while !state.is_handshake_finished() {
        if state.is_my_turn() {
            let size = state.write_message(&[], &mut buf)?;
            send(&mut socket, &buf[..size])?;
        } else {
            state.read_message(&packet(&mut socket)?, &mut buf)?;
        }
    }
    let remote = state
        .get_remote_static()
        .context("Missing peer identity")?
        .to_vec();
    let hash = state.get_handshake_hash().to_vec();
    let name: String = remote.iter().map(|b| format!("{b:02x}")).collect();
    // A computer that connects (initiator) belongs to one other computer. A computer
    // that is connected to (responder) may be trusted by any number of them.
    let known = if initiator {
        match fs::read(dir.join("trusted.peer")) {
            Ok(old) => {
                ensure!(old == remote, "The peer identity changed");
                true
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        }
    } else {
        adopt_single_pairing(dir)?;
        // Someone removed this computer: refuse it quietly, without asking again.
        ensure!(
            !dir.join(REMOVED).join(&name).is_file(),
            "This computer was removed"
        );
        dir.join(TRUSTED).join(&name).is_file()
    };
    let mut chan = Channel {
        socket,
        noise: state.into_transport_mode()?,
        remote: name.clone(),
    };
    let code = shared_code(&mut chan, &hash, initiator)?;
    ensure!(known || approve(&format!("{code:06}")), "Pairing declined");
    chan.set_read_timeout(Duration::from_secs(120))?;
    chan.write(b"approved")?;
    ensure!(chan.read()? == b"approved", "Peer did not approve");
    if !known {
        if initiator {
            persist(dir, "trusted.peer", &remote)?;
        } else {
            persist(&dir.join(TRUSTED), &name, b"{}")?;
        }
    }
    chan.socket
        .set_read_timeout(Some(Duration::from_secs(75)))?;
    Ok(chan)
}
