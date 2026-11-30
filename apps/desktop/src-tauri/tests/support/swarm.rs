//! A torrent swarm on this machine for engine tests: a torrent made here, a
//! tracker that knows one peer, and a second `aria2c` seeding the file.
//! Nothing leaves 127.0.0.1.

use std::net::{Ipv4Addr, SocketAddr, TcpListener as StdTcpListener};
use std::path::Path;
use std::process::Stdio;

use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::process::{Child, Command};

const PIECE: usize = 64 * 1024;

/// A one-file torrent.
pub struct Torrent {
    /// The contents of the `.torrent` file.
    pub file: Vec<u8>,
    /// The hash that names the torrent, as hex.
    pub info_hash: String,
}

impl Torrent {
    pub fn of(name: &str, body: &[u8], tracker: SocketAddr) -> Self {
        let pieces: Vec<u8> = body
            .chunks(PIECE)
            .flat_map(|piece| Sha1::digest(piece).to_vec())
            .collect();

        // Bencoding: keys in sorted order, strings as "<length>:<bytes>".
        let mut info = format!(
            "d6:lengthi{}e4:name{}:{}12:piece lengthi{}e6:pieces{}:",
            body.len(),
            name.len(),
            name,
            PIECE,
            pieces.len()
        )
        .into_bytes();
        info.extend_from_slice(&pieces);
        info.push(b'e');

        let announce = announce_url(tracker);
        let mut file = format!("d8:announce{}:{}4:info", announce.len(), announce).into_bytes();
        file.extend_from_slice(&info);
        file.push(b'e');

        let info_hash = Sha1::digest(&info)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Self { file, info_hash }
    }

    /// A magnet link for this torrent that names the tracker.
    pub fn magnet(&self, tracker: SocketAddr) -> String {
        let announce = announce_url(tracker)
            .replace(':', "%3A")
            .replace('/', "%2F");
        format!("magnet:?xt=urn:btih:{}&tr={announce}", self.info_hash)
    }
}

fn announce_url(tracker: SocketAddr) -> String {
    format!("http://{tracker}/announce")
}

/// A port nothing is using right now.
pub fn free_port() -> u16 {
    StdTcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|listener| listener.local_addr())
        .expect("free port")
        .port()
}

/// A tracker that answers every announce with the same single peer.
pub async fn start_tracker(peer_port: u16) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind tracker");
    let addr = listener.local_addr().expect("tracker address");

    let mut reply = b"d8:intervali2e5:peers6:".to_vec();
    reply.extend_from_slice(&Ipv4Addr::LOCALHOST.octets());
    reply.extend_from_slice(&peer_port.to_be_bytes());
    reply.push(b'e');

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let reply = reply.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut buf = [0u8; 1024];
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => head.extend_from_slice(&buf[..n]),
                    }
                }
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    reply.len()
                );
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&reply).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    addr
}

/// Starts an `aria2c` that already has the whole file in `dir` and uploads it
/// at no more than `upload_limit` (aria2's syntax, such as "1M"). It stops
/// when the returned handle is dropped.
pub fn start_seeder(
    aria2c: &Path,
    dir: &Path,
    torrent_file: &Path,
    port: u16,
    upload_limit: &str,
) -> Child {
    Command::new(aria2c)
        .arg("--no-conf=true")
        .arg(format!("--dir={}", dir.display()))
        .arg(format!("--listen-port={port}"))
        .arg("--check-integrity=true")
        .arg("--bt-hash-check-seed=true")
        // Seed for as long as the test runs.
        .arg("--seed-ratio=0.0")
        .arg(format!("--max-upload-limit={upload_limit}"))
        .arg("--enable-dht=false")
        .arg("--enable-dht6=false")
        .arg("--bt-enable-lpd=false")
        .arg("--enable-peer-exchange=false")
        .arg(format!("--stop-with-process={}", std::process::id()))
        .arg("--quiet=true")
        .arg(torrent_file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("start the seeding aria2c")
}
