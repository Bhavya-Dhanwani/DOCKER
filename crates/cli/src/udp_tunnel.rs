//! UDP services on Windows and macOS. WSL (and Lima) pass the VM's TCP ports on to the host, but not UDP, so the
//! datagrams travel inside TCP: a relay on the host listens on `127.0.0.1:<port>/udp` and opens one connection per
//! client to the tunnel beside the engine, which sends them to that port inside the VM.
//!
//! Protocol: the host sends a port (two bytes). Port 0 asks for the UDP ports there are (one per line). Any other
//! port makes the connection a stream of datagrams in both directions, each prefixed by its length (two bytes).
use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// Where the tunnel listens beside the engine (loopback: the host reaches it through the VM's port forwarding).
pub const PORT: u16 = 5758;
const IDLE: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(300);

fn write_frame(to: &mut impl Write, data: &[u8]) -> io::Result<()> {
    let n = u16::try_from(data.len()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut frame = Vec::with_capacity(data.len() + 2);
    frame.extend_from_slice(&n.to_be_bytes());
    frame.extend_from_slice(data);
    to.write_all(&frame)
}

fn read_frame(from: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut n = [0u8; 2];
    from.read_exact(&mut n)?;
    let mut data = vec![0; usize::from(u16::from_be_bytes(n))];
    from.read_exact(&mut data)?;
    Ok(data)
}

// ---- beside the engine

/// Serve the tunnel in the background. `ports` is what is published right now.
pub fn serve(listener: TcpListener, ports: Arc<Mutex<Vec<u16>>>) {
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let ports = ports.clone();
            thread::spawn(move || {
                let _ = answer(stream, &ports);
            });
        }
    });
}

fn answer(mut stream: TcpStream, ports: &Mutex<Vec<u16>>) -> io::Result<()> {
    stream.set_read_timeout(Some(IDLE))?;
    let mut p = [0u8; 2];
    stream.read_exact(&mut p)?;
    let port = u16::from_be_bytes(p);
    let published = ports.lock().map(|l| l.clone()).unwrap_or_default();
    if port == 0 {
        let list: String = published.iter().map(|p| format!("{p}\n")).collect();
        return stream.write_all(list.as_bytes());
    }
    // only what is published: the tunnel is not a way to any other port
    if !published.contains(&port) {
        return Ok(());
    }
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    socket.connect((Ipv4Addr::LOCALHOST, port))?;
    socket.set_read_timeout(Some(SHORT))?;
    let done = Arc::new(AtomicBool::new(false));
    let (replies, finished, mut back) = (socket.try_clone()?, done.clone(), stream.try_clone()?);
    let t = thread::spawn(move || {
        let mut b = vec![0; 65535];
        while !finished.load(Ordering::Relaxed) {
            if let Ok(n) = replies.recv(&mut b)
                && write_frame(&mut back, &b[..n]).is_err()
            {
                break;
            }
        }
    });
    while let Ok(data) = read_frame(&mut stream) {
        let _ = socket.send(&data);
    }
    done.store(true, Ordering::Relaxed);
    let _ = t.join();
    Ok(())
}

// ---- on the host

fn open(tunnel: SocketAddr, port: u16) -> io::Result<TcpStream> {
    let mut s = TcpStream::connect_timeout(&tunnel, Duration::from_secs(3))?;
    s.set_nodelay(true)?;
    s.write_all(&port.to_be_bytes())?;
    Ok(s)
}

/// The UDP ports the cluster publishes right now.
pub fn published(tunnel: SocketAddr) -> io::Result<HashSet<u16>> {
    let mut s = open(tunnel, 0)?;
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut text = String::new();
    s.read_to_string(&mut text)?;
    Ok(text.lines().filter_map(|l| l.parse().ok()).collect())
}

/// Relay `socket` (the host's `127.0.0.1:<port>`) into the VM's `<port>` until `stop`.
fn relay_port(socket: UdpSocket, port: u16, tunnel: SocketAddr, stop: Arc<AtomicBool>) {
    type Clients = Arc<Mutex<HashMap<SocketAddr, TcpStream>>>;
    let clients: Clients = Arc::default();
    let mut b = vec![0; 65535];
    if socket.set_read_timeout(Some(SHORT)).is_err() {
        return;
    }
    while !stop.load(Ordering::Relaxed) {
        let Ok((n, client)) = socket.recv_from(&mut b) else { continue };
        let Ok(mut map) = clients.lock() else { return };
        if let Entry::Vacant(slot) = map.entry(client) {
            let Ok(stream) = open(tunnel, port) else { continue };
            let (Ok(mut replies), Ok(out)) = (stream.try_clone(), socket.try_clone()) else { continue };
            slot.insert(stream);
            let (clients, stop) = (clients.clone(), stop.clone());
            thread::spawn(move || {
                let _ = replies.set_read_timeout(Some(IDLE));
                while !stop.load(Ordering::Relaxed) {
                    let Ok(data) = read_frame(&mut replies) else { break };
                    let _ = out.send_to(&data, client);
                }
                if let Ok(mut map) = clients.lock() {
                    map.remove(&client);
                }
            });
        }
        if map.get_mut(&client).is_some_and(|s| write_frame(s, &b[..n]).is_err()) {
            map.remove(&client);
        }
    }
    if let Ok(mut map) = clients.lock() {
        for (_, s) in map.drain() {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// The host's relay: follow the published ports until the tunnel has been gone for a minute (the cluster is off).
pub fn relay(tunnel: SocketAddr, every: Duration) {
    let mut open_ports: HashMap<u16, Arc<AtomicBool>> = HashMap::new();
    let mut alive = Instant::now();
    while alive.elapsed() < IDLE {
        if let Ok(want) = published(tunnel) {
            alive = Instant::now();
            open_ports.retain(|p, stop| {
                let keep = want.contains(p);
                stop.store(!keep, Ordering::Relaxed);
                keep
            });
            for port in want {
                if open_ports.contains_key(&port) {
                    continue;
                }
                let Ok(socket) = UdpSocket::bind((Ipv4Addr::LOCALHOST, port)) else { continue }; // taken: try again later
                let stop = Arc::new(AtomicBool::new(false));
                let s = stop.clone();
                thread::spawn(move || relay_port(socket, port, tunnel, s));
                open_ports.insert(port, stop);
            }
        }
        thread::sleep(every);
    }
    for stop in open_ports.values() {
        stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_keep_datagrams_apart() {
        let mut wire = vec![];
        write_frame(&mut wire, b"one").unwrap();
        write_frame(&mut wire, b"").unwrap();
        write_frame(&mut wire, b"three").unwrap();
        let mut r = &wire[..];
        for want in [&b"one"[..], b"", b"three"] {
            assert_eq!(read_frame(&mut r).unwrap(), want);
        }
        assert!(read_frame(&mut r).is_err() && write_frame(&mut vec![], &[0; 70000]).is_err());
    }

    #[test]
    fn a_datagram_goes_through_the_tunnel_and_back_to_its_sender() {
        // "inside the VM": a UDP echo that stands for a published service, and the tunnel
        let echo = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = echo.local_addr().unwrap().port();
        thread::spawn(move || {
            let mut b = [0u8; 64];
            while let Ok((n, from)) = echo.recv_from(&mut b) {
                let _ = echo.send_to(&b[..n], from);
            }
        });
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let tunnel = listener.local_addr().unwrap();
        serve(listener, Arc::new(Mutex::new(vec![port])));
        assert_eq!(published(tunnel).unwrap(), HashSet::from([port]));
        // "on the host": its own socket stands for 127.0.0.1:<port> there (the same number is taken by the echo here)
        let host = UdpSocket::bind("127.0.0.1:0").unwrap();
        let front = host.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let t = thread::spawn(move || relay_port(host, port, tunnel, s));
        for msg in [&b"ping"[..], b"pong"] {
            let c = UdpSocket::bind("127.0.0.1:0").unwrap();
            c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            for _ in 0..2 {
                c.send_to(msg, front).unwrap();
                let mut b = [0u8; 64];
                let (n, from) = c.recv_from(&mut b).unwrap();
                assert_eq!((&b[..n], from), (msg, front));
            }
        }
        // a port that is not published goes nowhere
        let mut s = open(tunnel, port.wrapping_add(1).max(1)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        assert_eq!(s.read(&mut [0u8; 1]).unwrap_or(0), 0);
        stop.store(true, Ordering::Relaxed);
        t.join().unwrap();
    }
}
