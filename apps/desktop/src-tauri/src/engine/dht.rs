//! Gives aria2 a first list of DHT nodes.
//!
//! A torrent with no working tracker finds its peers through the DHT network,
//! and to join that a client must already know some of its nodes. aria2 keeps
//! a table of them between runs, but cannot build the first one: given only a
//! starting node it asks it for peers, never for nodes, and learns nothing.
//! So before the first torrent, this asks the starting node for nodes and
//! writes them where aria2 will look.
//!
//! That is all this does. It never asks about a torrent, and every download
//! is aria2's. It runs only when the user starts a torrent and the table is
//! empty.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::Path;
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::time::Instant;

/// Enough nodes for aria2 to carry on by itself.
const WANTED_NODES: usize = 100;
/// The most nodes ever asked, however little comes back.
const MAX_QUESTIONS: usize = 60;
/// How many times each starting node is asked.
const STARTER_QUESTIONS: usize = 3;
const QUESTIONS_PER_ROUND: usize = 8;
const ROUND: Duration = Duration::from_millis(500);
const TIME_LIMIT: Duration = Duration::from_secs(5);

/// The size of aria2's table file with no nodes in it, and of each node after.
const TABLE_HEADER: u64 = 56;

type NodeId = [u8; 20];

/// Whether aria2's table at `path` already names at least one node.
pub fn table_has_nodes(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|file| file.len() > TABLE_HEADER)
}

/// Asks the starting nodes (each "host:port") and the nodes they name for
/// more nodes, and writes what was found as aria2's table at `path`. Returns
/// how many nodes were written; with none, nothing is written.
pub async fn seed_table(path: &Path, entry_points: &[&str]) -> std::io::Result<usize> {
    let mut starters = Vec::new();
    for entry_point in entry_points {
        // One that cannot be looked up is passed over; another may do.
        if let Ok(addresses) = tokio::net::lookup_host(entry_point).await {
            starters.extend(addresses.filter_map(|addr| match addr {
                SocketAddr::V4(v4) => Some(v4),
                SocketAddr::V6(_) => None,
            }));
        }
    }
    if starters.is_empty() {
        return Err(std::io::Error::other("no DHT starting node could be found"));
    }
    // Nodes on this machine or the local network are only believed when the
    // starting nodes are themselves local, as they are in tests.
    let local_allowed = starters.iter().all(|node| !routable(*node.ip()));

    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    let own_id = random_id()?;
    let mut found: HashMap<NodeId, SocketAddrV4> = HashMap::new();
    let mut asked: HashSet<SocketAddrV4> = HashSet::new();
    let mut questions = 0;
    let mut to_ask = Vec::new();
    // A starting node answers each question with a different handful of
    // nodes, and some of those will be gone, so each is asked a few times.
    for _ in 0..STARTER_QUESTIONS {
        to_ask.extend(starters.iter().copied());
    }
    let deadline = Instant::now() + TIME_LIMIT;
    let mut reply = [0u8; 2048];

    while found.len() < WANTED_NODES && questions < MAX_QUESTIONS && Instant::now() < deadline {
        let mut sent = 0;
        while sent < QUESTIONS_PER_ROUND && questions < MAX_QUESTIONS {
            let Some(node) = to_ask.pop() else { break };
            // Only a starting node is asked more than once.
            if asked.insert(node) || starters.contains(&node) {
                let _ = socket
                    .send_to(&find_node(&own_id, &random_id()?), node)
                    .await;
                sent += 1;
                questions += 1;
            }
        }
        let round_ends = Instant::now() + ROUND;
        while let Ok(Ok((length, from))) =
            tokio::time::timeout_at(round_ends, socket.recv_from(&mut reply)).await
        {
            // Only answers from nodes that were asked count.
            let SocketAddr::V4(from) = from else { continue };
            if !asked.contains(&from) {
                continue;
            }
            for (id, node) in nodes_in(&reply[..length]) {
                let usable = node.port() != 0 && (local_allowed || routable(*node.ip()));
                if usable && found.len() < WANTED_NODES * 2 && found.insert(id, node).is_none() {
                    to_ask.push(node);
                }
            }
        }
        // Nobody left to ask and nothing new came in: waiting longer is no use.
        if sent == 0 && to_ask.is_empty() {
            break;
        }
    }

    if found.is_empty() {
        return Ok(0);
    }
    write_table(path, &own_id, &found)?;
    Ok(found.len())
}

/// Whether an address is one on the open internet.
fn routable(ip: Ipv4Addr) -> bool {
    !(ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast())
}

fn random_id() -> std::io::Result<NodeId> {
    let mut id = [0u8; 20];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut id)?;
    Ok(id)
}

/// A DHT "find_node" question (BEP 5), asking for the nodes nearest `target`.
fn find_node(own_id: &NodeId, target: &NodeId) -> Vec<u8> {
    let mut message = b"d1:ad2:id20:".to_vec();
    message.extend_from_slice(own_id);
    message.extend_from_slice(b"6:target20:");
    message.extend_from_slice(target);
    message.extend_from_slice(b"e1:q9:find_node1:t2:mb1:y1:qe");
    message
}

/// The nodes named in an answer: 26 bytes each, an id, an IPv4 address and a port.
fn nodes_in(reply: &[u8]) -> Vec<(NodeId, SocketAddrV4)> {
    let Some(nodes) = dict_get(reply, b"r")
        .and_then(|answer| dict_get(answer, b"nodes"))
        .and_then(string)
    else {
        return Vec::new();
    };
    nodes
        .as_chunks::<26>()
        .0
        .iter()
        .map(|node| {
            let mut id = [0u8; 20];
            id.copy_from_slice(&node[..20]);
            let ip = Ipv4Addr::new(node[20], node[21], node[22], node[23]);
            let port = u16::from_be_bytes([node[24], node[25]]);
            (id, SocketAddrV4::new(ip, port))
        })
        .collect()
}

// Just enough bencoding to read an answer that may be hostile: every step is
// bounds-checked, and nesting is limited.

/// The value stored under `key` in the dictionary that `data` starts with.
fn dict_get<'a>(data: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let mut rest = data.strip_prefix(b"d")?;
    while !rest.starts_with(b"e") {
        let (name, after_name) = split_string(rest)?;
        let value_length = value_length(after_name, 0)?;
        if name == key {
            return Some(&after_name[..value_length]);
        }
        rest = &after_name[value_length..];
    }
    None
}

/// The bytes of a bencoded string.
fn string(data: &[u8]) -> Option<&[u8]> {
    split_string(data).map(|(text, _)| text)
}

/// A bencoded string at the start of `data`, and what follows it.
fn split_string(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = data.iter().take(8).position(|byte| *byte == b':')?;
    let length: usize = std::str::from_utf8(&data[..colon]).ok()?.parse().ok()?;
    let rest = &data[colon + 1..];
    (length <= rest.len()).then(|| rest.split_at(length))
}

/// How many bytes the bencoded value at the start of `data` takes up.
fn value_length(data: &[u8], depth: u8) -> Option<usize> {
    if depth > 8 {
        return None;
    }
    match data.first()? {
        b'i' => data
            .iter()
            .position(|byte| *byte == b'e')
            .map(|end| end + 1),
        b'l' | b'd' => {
            let mut at = 1;
            while *data.get(at)? != b'e' {
                at += value_length(&data[at..], depth + 1)?;
            }
            Some(at + 1)
        }
        _ => {
            let (text, _) = split_string(data)?;
            let digits = data.iter().position(|byte| *byte == b':')?;
            Some(digits + 1 + text.len())
        }
    }
}

/// Writes aria2's routing table file (format version 3, in its manual under
/// "DHT routing table file format"): a 56-byte header, then 56 bytes a node.
fn write_table(
    path: &Path,
    own_id: &NodeId,
    nodes: &HashMap<NodeId, SocketAddrV4>,
) -> std::io::Result<()> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0);

    let mut table = Vec::with_capacity(56 * (nodes.len() + 1));
    table.extend_from_slice(&[0xA1, 0xA2, 0x02, 0, 0, 0, 0x00, 0x03]);
    table.extend_from_slice(&now.to_be_bytes());
    table.extend_from_slice(&[0; 8]);
    table.extend_from_slice(own_id);
    table.extend_from_slice(&[0; 4]);
    table.extend_from_slice(&(nodes.len() as u32).to_be_bytes());
    table.extend_from_slice(&[0; 4]);
    for (id, node) in nodes {
        // The address takes 6 of the 24 bytes kept for it.
        table.push(6);
        table.extend_from_slice(&[0; 7]);
        table.extend_from_slice(&node.ip().octets());
        table.extend_from_slice(&node.port().to_be_bytes());
        table.extend_from_slice(&[0; 18]);
        table.extend_from_slice(id);
        table.extend_from_slice(&[0; 4]);
    }

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Written beside and moved into place, so aria2 never reads half a table.
    let part = path.with_extension("part");
    std::fs::write(&part, table)?;
    std::fs::rename(part, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(nodes: &[u8]) -> Vec<u8> {
        let mut reply = b"d2:ip6:\x01\x02\x03\x04\x05\x061:rd2:id20:".to_vec();
        reply.extend_from_slice(&[7; 20]);
        reply.extend_from_slice(format!("5:nodes{}:", nodes.len()).as_bytes());
        reply.extend_from_slice(nodes);
        reply.extend_from_slice(b"e1:t2:mb1:v4:abcd1:y1:re");
        reply
    }

    fn node(id: u8, ip: [u8; 4], port: u16) -> Vec<u8> {
        let mut bytes = vec![id; 20];
        bytes.extend_from_slice(&ip);
        bytes.extend_from_slice(&port.to_be_bytes());
        bytes
    }

    #[test]
    fn reads_the_nodes_out_of_an_answer() {
        let two = [node(1, [10, 0, 0, 1], 6881), node(2, [10, 0, 0, 2], 51413)].concat();
        let found = nodes_in(&answer(&two));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, [1; 20]);
        assert_eq!(found[1].1, "10.0.0.2:51413".parse().unwrap());
    }

    #[test]
    fn makes_nothing_of_a_broken_answer() {
        let whole = answer(&node(1, [10, 0, 0, 1], 6881));
        for cut in 0..whole.len() {
            // No panic, whatever arrives.
            let _ = nodes_in(&whole[..cut]);
        }
        assert!(nodes_in(b"d1:rd5:nodes999999:abce").is_empty());
        assert!(nodes_in(b"d1:eli201e5:errore1:y1:ee").is_empty());
        assert!(nodes_in(&[b'l'; 64]).is_empty());
        assert!(nodes_in(b"").is_empty());
    }

    #[test]
    fn only_open_internet_addresses_are_routable() {
        assert!(routable(Ipv4Addr::new(93, 184, 216, 34)));
        for local in [
            [127, 0, 0, 1],
            [10, 1, 2, 3],
            [192, 168, 1, 1],
            [169, 254, 0, 1],
            [0, 0, 0, 0],
        ] {
            assert!(!routable(Ipv4Addr::from(local)));
        }
    }

    /// A stand-in DHT node on this machine: it answers every question with
    /// `count` nodes, all on 127.0.0.0/8 so nothing leaves the machine.
    async fn local_node(count: u8) -> SocketAddr {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        tokio::spawn(async move {
            let mut question = [0u8; 512];
            let mut next = 0u8;
            while let Ok((length, from)) = socket.recv_from(&mut question).await {
                assert!(question[..length].windows(9).any(|w| w == b"find_node"));
                let nodes: Vec<u8> = (0..count)
                    .flat_map(|_| {
                        next = next.wrapping_add(1);
                        // Port 9 (discard): asked, these never answer.
                        node(next, [127, 0, 1, next], 9)
                    })
                    .collect();
                let _ = socket.send_to(&answer(&nodes), from).await;
            }
        });
        addr
    }

    #[tokio::test]
    async fn writes_a_table_aria2_can_read_from_what_a_node_answers() {
        let dir = std::env::temp_dir().join(format!("mbiro-dht-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("dht.dat");
        assert!(!table_has_nodes(&path));

        // It is asked three times and names twenty new nodes each time. Those
        // are asked in turn and say nothing, so sixty is all there is.
        let entry = local_node(20).await;
        let written = seed_table(&path, &[&entry.to_string()]).await.unwrap();
        assert_eq!(written, 60);
        assert!(table_has_nodes(&path));

        let table = std::fs::read(&path).unwrap();
        assert_eq!(table.len(), 56 * 61);
        assert_eq!(&table[..8], &[0xA1, 0xA2, 0x02, 0, 0, 0, 0, 3]);
        assert_eq!(&table[48..52], &60u32.to_be_bytes());
        // The first node: address length, then the address where aria2 expects it.
        assert_eq!(table[56], 6);
        assert_eq!(&table[64..67], &[127, 0, 1]);
        assert_eq!(&table[68..70], &9u16.to_be_bytes());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Run by hand with `--ignored`: it asks the real starting node.
    #[tokio::test]
    #[ignore = "uses the network"]
    async fn the_real_starting_node_gives_enough_nodes() {
        let dir = std::env::temp_dir().join(format!("mbiro-dht-real-{}", std::process::id()));
        let path = dir.join("dht.dat");
        let started = std::time::Instant::now();
        let written = seed_table(&path, &crate::engine::aria2::DHT_ENTRY_POINTS)
            .await
            .unwrap();
        println!("{written} nodes in {:?}", started.elapsed());
        assert!(written >= 50);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn writes_nothing_when_no_node_answers() {
        let dir = std::env::temp_dir().join(format!("mbiro-dht-none-{}", std::process::id()));
        let path = dir.join("dht.dat");
        // A bound socket that never answers.
        let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let entry = silent.local_addr().unwrap().to_string();
        assert_eq!(seed_table(&path, &[&entry]).await.unwrap(), 0);
        assert!(!path.exists());
    }
}
