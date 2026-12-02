//! Asks the router to let torrent peers reach this Mac.
//!
//! Behind a home router nobody outside can start a connection to aria2, and
//! most peers in a swarm are in the same position, so two such peers can never
//! reach each other. Routers that allow it will forward a port on request.
//! aria2 cannot ask, so this does: first by NAT-PMP, then by UPnP.
//!
//! Only the two ports aria2 already listens on for torrents are forwarded, to
//! the same port numbers, only once the user has started a torrent, and the
//! request lapses by itself within the hour if the app is not there to renew
//! it. A router that supports neither protocol, or has them switched off,
//! simply never answers and torrents work as they did before.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use igd_next::aio::tokio::Tokio;
use igd_next::aio::Gateway;
use igd_next::{PortMappingProtocol, SearchOptions};
use tokio::net::UdpSocket;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

/// How long the router keeps a port open without hearing from us again.
const LEASE: Duration = Duration::from_secs(3600);
/// How often an open port is asked for again, well inside the lease.
const RENEW_EVERY: Duration = Duration::from_secs(1500);
/// How long to wait before asking a router that said nothing the first time.
/// It may have been switched on since, or the Mac may have changed network.
const RETRY_EVERY: Duration = Duration::from_secs(900);
const NAT_PMP_PORT: u16 = 5351;
/// NAT-PMP is asked this many times, waiting twice as long each time.
const NAT_PMP_TRIES: u32 = 3;
const NAT_PMP_FIRST_WAIT: Duration = Duration::from_millis(250);
const UPNP_SEARCH: Duration = Duration::from_secs(3);
const CLOSE_LIMIT: Duration = Duration::from_secs(2);

/// The ports aria2 listens on for torrents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ports {
    /// Peers connect here, over TCP.
    pub peers: u16,
    /// DHT messages arrive here, over UDP.
    pub dht: u16,
}

/// How the ports were opened, which is also how to close them.
enum Opened {
    NatPmp(SocketAddr),
    Upnp(Box<Gateway<Tokio>>),
}

/// Keeps the ports open for as long as it lives.
pub struct PortMapper {
    ports: Ports,
    opened: Arc<Mutex<Option<Opened>>>,
    task: JoinHandle<()>,
}

impl PortMapper {
    /// Starts asking in the background. Nothing waits on the answer.
    pub fn start(ports: Ports, description: &'static str) -> Self {
        let opened = Arc::new(Mutex::new(None));
        let shared = opened.clone();
        let task = tokio::spawn(async move {
            loop {
                let result = open(ports, description).await;
                let wait = if result.is_some() {
                    RENEW_EVERY
                } else {
                    RETRY_EVERY
                };
                *shared.lock().await = result;
                tokio::time::sleep(wait).await;
            }
        });
        Self {
            ports,
            opened,
            task,
        }
    }

    pub fn ports(&self) -> Ports {
        self.ports
    }

    /// Stops renewing and asks the router to close the ports now.
    pub async fn stop(self) {
        self.task.abort();
        let _ = self.task.await;
        if let Some(opened) = self.opened.lock().await.take() {
            let _ = tokio::time::timeout(CLOSE_LIMIT, close(&opened, self.ports)).await;
        }
    }
}

async fn open(ports: Ports, description: &str) -> Option<Opened> {
    if let Some(gateway) = default_gateway().map(|ip| SocketAddr::from((ip, NAT_PMP_PORT))) {
        if nat_pmp_open(gateway, ports).await {
            return Some(Opened::NatPmp(gateway));
        }
    }
    upnp_open(ports, description)
        .await
        .map(|gateway| Opened::Upnp(Box::new(gateway)))
}

async fn close(opened: &Opened, ports: Ports) {
    match opened {
        Opened::NatPmp(gateway) => {
            let _ = nat_pmp(*gateway, NatPmpOp::Tcp, ports.peers, 0).await;
            let _ = nat_pmp(*gateway, NatPmpOp::Udp, ports.dht, 0).await;
        }
        Opened::Upnp(gateway) => {
            let _ = gateway
                .remove_port(PortMappingProtocol::TCP, ports.peers)
                .await;
            let _ = gateway
                .remove_port(PortMappingProtocol::UDP, ports.dht)
                .await;
        }
    }
}

// ----------------------------------------------------------------- NAT-PMP

/// NAT-PMP's operation codes (RFC 6886, section 3.3).
#[derive(Clone, Copy)]
enum NatPmpOp {
    Udp = 1,
    Tcp = 2,
}

/// Opens both ports, or neither. aria2 tells peers its own port number, so a
/// router that will only offer a different outside port is no use: whatever it
/// gave is handed back.
async fn nat_pmp_open(gateway: SocketAddr, ports: Ports) -> bool {
    let lease = LEASE.as_secs() as u32;
    let peers = nat_pmp(gateway, NatPmpOp::Tcp, ports.peers, lease).await;
    if peers != Some(ports.peers) {
        if peers.is_some() {
            let _ = nat_pmp(gateway, NatPmpOp::Tcp, ports.peers, 0).await;
        }
        return false;
    }
    // The peer port is the one that matters. The DHT port is a bonus.
    if nat_pmp(gateway, NatPmpOp::Udp, ports.dht, lease).await != Some(ports.dht) {
        let _ = nat_pmp(gateway, NatPmpOp::Udp, ports.dht, 0).await;
    }
    true
}

/// Asks for `port` to be forwarded to the same port here for `lease` seconds,
/// or with a lease of zero, for that forwarding to end. Returns the outside
/// port the router granted.
async fn nat_pmp(gateway: SocketAddr, op: NatPmpOp, port: u16, lease: u32) -> Option<u16> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    let mut request = vec![0, op as u8, 0, 0];
    request.extend_from_slice(&port.to_be_bytes());
    // Closing asks for no outside port at all, as the RFC requires.
    let outside = if lease == 0 { 0 } else { port };
    request.extend_from_slice(&outside.to_be_bytes());
    request.extend_from_slice(&lease.to_be_bytes());

    let mut wait = NAT_PMP_FIRST_WAIT;
    let mut reply = [0u8; 32];
    for _ in 0..NAT_PMP_TRIES {
        socket.send_to(&request, gateway).await.ok()?;
        let deadline = tokio::time::Instant::now() + wait;
        while let Ok(Ok((length, from))) =
            tokio::time::timeout_at(deadline, socket.recv_from(&mut reply)).await
        {
            if from == gateway {
                return nat_pmp_granted(&reply[..length], op, port);
            }
        }
        wait *= 2;
    }
    None
}

/// The outside port in a router's answer, if the answer is a success for the
/// port that was asked about.
fn nat_pmp_granted(reply: &[u8], op: NatPmpOp, port: u16) -> Option<u16> {
    let ours = reply.len() >= 16
        && reply[0] == 0
        && reply[1] == 128 + op as u8
        && reply[2..4] == [0, 0]
        && reply[8..10] == port.to_be_bytes();
    ours.then(|| u16::from_be_bytes([reply[10], reply[11]]))
}

/// The router this Mac sends its traffic through.
#[cfg(target_os = "macos")]
fn default_gateway() -> Option<Ipv4Addr> {
    let output = std::process::Command::new("/sbin/route")
        .args(["-n", "get", "default"])
        .output()
        .ok()?;
    gateway_in(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(target_os = "macos"))]
fn default_gateway() -> Option<Ipv4Addr> {
    None
}

/// The gateway named in the output of `route -n get default`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn gateway_in(route_output: &str) -> Option<Ipv4Addr> {
    route_output
        .lines()
        .find_map(|line| line.trim().strip_prefix("gateway:"))
        .and_then(|address| address.trim().parse().ok())
}

// -------------------------------------------------------------------- UPnP

async fn upnp_open(ports: Ports, description: &str) -> Option<Gateway<Tokio>> {
    let mut options = SearchOptions::default();
    options.timeout = Some(UPNP_SEARCH);
    options.single_search_timeout = Some(UPNP_SEARCH);
    let gateway = igd_next::aio::tokio::search_gateway(options).await.ok()?;
    let here = local_address_towards(gateway.addr).await?;
    let lease = LEASE.as_secs() as u32;
    gateway
        .add_port(
            PortMappingProtocol::TCP,
            ports.peers,
            SocketAddrV4::new(here, ports.peers).into(),
            lease,
            description,
        )
        .await
        .ok()?;
    // The peer port is the one that matters. The DHT port is a bonus.
    let _ = gateway
        .add_port(
            PortMappingProtocol::UDP,
            ports.dht,
            SocketAddrV4::new(here, ports.dht).into(),
            lease,
            description,
        )
        .await;
    Some(gateway)
}

/// This Mac's address on the network it reaches `target` through. No packet
/// is sent: connecting a UDP socket only picks the route.
async fn local_address_towards(target: SocketAddr) -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    socket.connect(target).await.ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a stand-in router was asked: operation, port here, port outside, lease.
    type Asked = (u8, u16, u16, u32);

    /// A stand-in router on this machine that speaks NAT-PMP. It grants the
    /// outside port asked for, moved up by `shift`, and records every request.
    async fn router(shift: u16) -> (SocketAddr, Arc<Mutex<Vec<Asked>>>) {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        tokio::spawn(async move {
            let mut request = [0u8; 32];
            while let Ok((length, from)) = socket.recv_from(&mut request).await {
                assert_eq!(length, 12);
                let port = u16::from_be_bytes([request[4], request[5]]);
                let outside = u16::from_be_bytes([request[6], request[7]]);
                let lease = u32::from_be_bytes(request[8..12].try_into().unwrap());
                log.lock().await.push((request[1], port, outside, lease));
                let granted = if lease == 0 { 0 } else { outside + shift };
                let mut reply = vec![0, 128 + request[1], 0, 0, 0, 0, 0, 9];
                reply.extend_from_slice(&port.to_be_bytes());
                reply.extend_from_slice(&granted.to_be_bytes());
                reply.extend_from_slice(&lease.to_be_bytes());
                let _ = socket.send_to(&reply, from).await;
            }
        });
        (addr, asked)
    }

    const PORTS: Ports = Ports {
        peers: 51000,
        dht: 51001,
    };

    #[tokio::test]
    async fn opens_both_ports_on_a_router_that_agrees_and_closes_them() {
        let (gateway, asked) = router(0).await;
        assert!(nat_pmp_open(gateway, PORTS).await);
        assert_eq!(
            *asked.lock().await,
            [(2, 51000, 51000, 3600), (1, 51001, 51001, 3600)]
        );

        close(&Opened::NatPmp(gateway), PORTS).await;
        assert_eq!(
            asked.lock().await[2..],
            [(2, 51000, 0, 0), (1, 51001, 0, 0)]
        );
    }

    #[tokio::test]
    async fn hands_back_a_port_the_router_moved() {
        let (gateway, asked) = router(7).await;
        assert!(!nat_pmp_open(gateway, PORTS).await);
        // Asked, was given 51007, gave it back, and left the DHT port alone.
        assert_eq!(
            *asked.lock().await,
            [(2, 51000, 51000, 3600), (2, 51000, 0, 0)]
        );
    }

    #[tokio::test]
    async fn a_silent_router_is_given_up_on() {
        let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let gateway = silent.local_addr().unwrap();
        let started = std::time::Instant::now();
        assert!(!nat_pmp_open(gateway, PORTS).await);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn only_a_success_for_the_port_asked_about_counts() {
        let reply = |op: u8, result: u8, port: u16, outside: u16| {
            let mut bytes = vec![0, op, 0, result, 0, 0, 0, 1];
            bytes.extend_from_slice(&port.to_be_bytes());
            bytes.extend_from_slice(&outside.to_be_bytes());
            bytes.extend_from_slice(&3600u32.to_be_bytes());
            bytes
        };
        let granted = |bytes: &[u8]| nat_pmp_granted(bytes, NatPmpOp::Tcp, 51000);
        assert_eq!(granted(&reply(130, 0, 51000, 51000)), Some(51000));
        assert_eq!(granted(&reply(130, 0, 51000, 4000)), Some(4000));
        // Refused, for another port, for UDP, or cut short.
        assert_eq!(granted(&reply(130, 2, 51000, 51000)), None);
        assert_eq!(granted(&reply(130, 0, 51001, 51001)), None);
        assert_eq!(granted(&reply(129, 0, 51000, 51000)), None);
        assert_eq!(granted(&reply(130, 0, 51000, 51000)[..12]), None);
        assert_eq!(granted(&[]), None);
    }

    /// Run by hand with `--ignored`, on a network whose router offers NAT-PMP
    /// or UPnP: it opens two ports on the real router and closes them again.
    #[tokio::test]
    #[ignore = "uses the router"]
    async fn the_real_router_opens_and_closes_the_ports() {
        let ports = Ports {
            peers: 51413,
            dht: 51414,
        };
        let opened = open(ports, "Mbiro test").await.expect("no router agreed");
        let how = match &opened {
            Opened::NatPmp(_) => "NAT-PMP".to_owned(),
            Opened::Upnp(gateway) => {
                let mut listed = Vec::new();
                for index in 0..64 {
                    match gateway.get_generic_port_mapping_entry(index).await {
                        Ok(entry) if entry.port_mapping_description == "Mbiro test" => {
                            listed.push(format!("{:?} {}", entry.protocol, entry.external_port));
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
                format!("UPnP, the router lists: {listed:?}")
            }
        };
        println!("opened by {how}");
        close(&opened, ports).await;
        if let Opened::Upnp(gateway) = &opened {
            let mut left = 0;
            for index in 0..64 {
                match gateway.get_generic_port_mapping_entry(index).await {
                    Ok(entry) if entry.port_mapping_description == "Mbiro test" => left += 1,
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            println!("left open after closing: {left}");
            assert_eq!(left, 0);
        }
    }

    #[test]
    fn reads_the_gateway_from_the_route_tool() {
        let output = "   route to: default\ndestination: default\n       mask: default\n    gateway: 192.168.1.254\n  interface: en0\n";
        assert_eq!(gateway_in(output), Some(Ipv4Addr::new(192, 168, 1, 254)));
        assert_eq!(
            gateway_in("route: writing to routing socket: not in table\n"),
            None
        );
        assert_eq!(gateway_in("    gateway: fe80::1%en0\n"), None);
    }
}
