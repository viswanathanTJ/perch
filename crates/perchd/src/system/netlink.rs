//! The two kernel dumps Perch needs over netlink: routes and TCP sockets.

use std::collections::HashMap;
use std::io;
use std::net::Ipv6Addr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

const HEADER: usize = 16;

fn dump(
    protocol: i32,
    kind: u16,
    payload: &[u8],
    buf: &mut Vec<u8>,
    mut each: impl FnMut(&[u8]),
) -> io::Result<()> {
    // SAFETY: plain socket calls; every pointer given comes with the length of its buffer.
    unsafe {
        let fd = libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_DGRAM | libc::SOCK_CLOEXEC,
            protocol,
        );
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = OwnedFd::from_raw_fd(fd);
        let timeout = libc::timeval {
            tv_sec: 1,
            tv_usec: 0,
        };
        let size = std::mem::size_of_val(&timeout) as libc::socklen_t;
        libc::setsockopt(
            fd.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            (&raw const timeout).cast(),
            size,
        );

        let mut request = Vec::with_capacity(HEADER + payload.len());
        request.extend(((HEADER + payload.len()) as u32).to_ne_bytes());
        request.extend(kind.to_ne_bytes());
        request.extend(((libc::NLM_F_REQUEST | libc::NLM_F_DUMP) as u16).to_ne_bytes());
        request.extend([0; 8]);
        request.extend(payload);
        if libc::send(fd.as_raw_fd(), request.as_ptr().cast(), request.len(), 0) < 0 {
            return Err(io::Error::last_os_error());
        }

        buf.resize(32 * 1024, 0);
        loop {
            let got = libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0);
            if got <= 0 {
                return Err(io::Error::last_os_error());
            }
            if messages(&buf[..got as usize], &mut each)? {
                return Ok(());
            }
        }
    }
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_ne_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_ne_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// Calls `each` with every message body in one datagram. `true` once the dump is over.
fn messages(mut data: &[u8], each: &mut impl FnMut(&[u8])) -> io::Result<bool> {
    while data.len() >= HEADER {
        let length = u32_at(data, 0).unwrap_or(0) as usize;
        let kind = i32::from(u16_at(data, 4).unwrap_or(0));
        if length < HEADER || length > data.len() {
            break;
        }
        match kind {
            libc::NLMSG_DONE => return Ok(true),
            libc::NLMSG_ERROR => {
                let code = u32_at(data, HEADER).unwrap_or(0) as i32;
                return Err(io::Error::from_raw_os_error(-code));
            }
            _ => each(&data[HEADER..length]),
        }
        data = &data[length.next_multiple_of(4).min(data.len())..];
    }
    Ok(false)
}

/// `(type, value)` of each route attribute; netlink pads them to four bytes.
fn attributes(mut data: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    std::iter::from_fn(move || {
        let length = u16_at(data, 0)? as usize;
        let kind = u16_at(data, 2)?;
        let value = data.get(4..length)?;
        data = &data[length.next_multiple_of(4).min(data.len())..];
        Some((kind, value))
    })
}

const RTA_OIF: u16 = 4;
const RTA_PRIORITY: u16 = 6;
const RTA_TABLE: u16 = 15;
const RT_TABLE_MAIN: u32 = 254;

#[derive(Debug, PartialEq)]
struct RouteEntry {
    table: u32,
    oif: u32,
    priority: u32,
    /// Prefix length: 0 is a default route; two /1 routes are how some VPNs write one.
    length: u8,
}

fn parse_route(body: &[u8]) -> Option<RouteEntry> {
    let (&length, &table, &kind) = (body.get(1)?, body.get(4)?, body.get(7)?);
    if kind != libc::RTN_UNICAST {
        return None;
    }
    let mut route = RouteEntry {
        table: u32::from(table),
        oif: 0,
        priority: 0,
        length,
    };
    for (attribute, value) in attributes(body.get(12..)?) {
        match attribute {
            RTA_OIF => route.oif = u32_at(value, 0)?,
            RTA_PRIORITY => route.priority = u32_at(value, 0)?,
            RTA_TABLE => route.table = u32_at(value, 0)?,
            _ => {}
        }
    }
    (route.oif != 0).then_some(route)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub interface: String,
    pub vpn: bool,
}

/// A default route through a tunnel in any table means a VPN carries the traffic.
/// Otherwise the best default of the main table says where it goes.
fn pick(
    routes: &[RouteEntry],
    name: impl Fn(u32) -> Option<String>,
    tunnel: impl Fn(&str) -> bool,
) -> Option<Route> {
    let defaults = || routes.iter().filter(|r| r.length <= 1);
    let vpn = defaults().filter_map(|r| name(r.oif)).find(|n| tunnel(n));
    if let Some(interface) = vpn {
        return Some(Route {
            interface,
            vpn: true,
        });
    }
    let best = defaults()
        .filter(|r| r.table == RT_TABLE_MAIN && r.length == 0)
        .min_by_key(|r| r.priority)?;
    Some(Route {
        interface: name(best.oif)?,
        vpn: false,
    })
}

fn interface_name(index: u32) -> Option<String> {
    let mut name = [0 as libc::c_char; libc::IF_NAMESIZE];
    // SAFETY: the buffer is IF_NAMESIZE long, which is what the call requires.
    unsafe {
        if libc::if_indextoname(index, name.as_mut_ptr()).is_null() {
            return None;
        }
        Some(
            std::ffi::CStr::from_ptr(name.as_ptr())
                .to_string_lossy()
                .into_owned(),
        )
    }
}

/// tun, tap, WireGuard and PPP devices.
fn is_tunnel(interface: &str) -> bool {
    tunnel_device(&std::path::Path::new("/sys/class/net").join(interface))
}

/// The same, for the interface's folder in `/sys/class/net`.
pub fn tunnel_device(dir: &std::path::Path) -> bool {
    let kind = std::fs::read_to_string(dir.join("type")).unwrap_or_default();
    let uevent = std::fs::read_to_string(dir.join("uevent")).unwrap_or_default();
    dir.join("tun_flags").exists()
        || uevent
            .lines()
            .any(|l| l == "DEVTYPE=wireguard" || l == "DEVTYPE=ppp")
        || matches!(kind.trim(), "512" | "65534")
}

pub fn default_route() -> Option<Route> {
    let mut routes = Vec::new();
    let mut buf = Vec::new();
    for family in [libc::AF_INET, libc::AF_INET6] {
        let mut request = [0u8; 12];
        request[0] = family as u8;
        let kept = |body: &[u8]| routes.extend(parse_route(body).filter(|r| r.length <= 1));
        // One family failing (IPv6 off) leaves the other's answer.
        let _ = dump(
            libc::NETLINK_ROUTE,
            libc::RTM_GETROUTE,
            &request,
            &mut buf,
            kept,
        );
    }
    pick(&routes, interface_name, is_tunnel)
}

const SOCK_DIAG_BY_FAMILY: u16 = 20;
const TCPDIAG_GETSOCK: u16 = 18;
const INET_DIAG_INFO: u16 = 2;
const DIAG_MESSAGE: usize = 72;
/// Offsets of `tcpi_bytes_acked` and `tcpi_bytes_received` in `struct tcp_info`.
const BYTES_ACKED: usize = 120;
const BYTES_RECEIVED: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Socket {
    pub inode: u32,
    /// Tells apart two sockets that were given the same inode one after the other.
    pub cookie: u64,
    /// Whose it is, as a user.
    pub uid: u32,
    pub sent: u64,
    pub received: u64,
}

/// `None` for loopback connections, which are not network use, and for sockets
/// whose kernel reports no byte counters.
fn parse_socket(body: &[u8]) -> Option<Socket> {
    let family = i32::from(*body.first()?);
    let destination: [u8; 16] = body.get(24..40)?.try_into().ok()?;
    let loopback = if family == libc::AF_INET {
        destination[0] == 127
    } else {
        let address = Ipv6Addr::from(destination);
        address.is_loopback() || address.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
    };
    // Source and destination equal means the peer is this machine.
    let local = body.get(8..24)? == destination;
    if loopback || local {
        return None;
    }
    let cookie = u64_at(body, 44)?;
    let uid = u32_at(body, 64)?;
    let inode = u32_at(body, 68)?;
    let (_, info) = attributes(body.get(DIAG_MESSAGE..)?).find(|a| a.0 == INET_DIAG_INFO)?;
    let (sent, received) = (u64_at(info, BYTES_ACKED)?, u64_at(info, BYTES_RECEIVED)?);
    (inode != 0).then_some(Socket {
        inode,
        cookie,
        uid,
        sent,
        received,
    })
}

const TIME_WAIT: u32 = 6;
const LISTEN: u32 = 10;

/// Every TCP socket in one of `states`, a bit per state, over IPv4 and IPv6.
fn dump_tcp(states: u32, extensions: u8, mut kept: impl FnMut(&[u8])) {
    let mut buf = Vec::new();
    // The older request covers both families in one walk of the kernel's table, and the
    // walk is what costs. A kernel that has dropped it gets one request per family.
    let mut request = [0u8; 60];
    request[3] = extensions;
    request[52..56].copy_from_slice(&states.to_ne_bytes());
    let mut any = false;
    let both = dump(
        libc::NETLINK_SOCK_DIAG,
        TCPDIAG_GETSOCK,
        &request,
        &mut buf,
        |body| {
            any = true;
            kept(body);
        },
    );
    if both.is_ok() || any {
        return;
    }
    for family in [libc::AF_INET, libc::AF_INET6] {
        let mut request = [0u8; 56];
        request[0] = family as u8;
        request[1] = libc::IPPROTO_TCP as u8;
        request[2] = extensions;
        request[4..8].copy_from_slice(&states.to_ne_bytes());
        let _ = dump(
            libc::NETLINK_SOCK_DIAG,
            SOCK_DIAG_BY_FAMILY,
            &request,
            &mut buf,
            &mut kept,
        );
    }
}

/// Every TCP socket on the machine that is connected to somewhere else.
pub fn tcp_sockets() -> Vec<Socket> {
    let mut sockets = Vec::new();
    let states = !(1 << TIME_WAIT | 1 << LISTEN);
    dump_tcp(states, 1 << (INET_DIAG_INFO - 1), |body| {
        sockets.extend(parse_socket(body))
    });
    sockets
}

/// `(inode, port)` of a listening socket. The port comes in network order.
fn parse_listener(body: &[u8]) -> Option<(u32, u16)> {
    let port = u16::from_be_bytes(body.get(4..6)?.try_into().ok()?);
    let inode = u32_at(body, 68)?;
    (inode != 0 && port != 0).then_some((inode, port))
}

/// Every TCP port something listens on, with the socket that does.
pub fn listeners() -> Vec<(u32, u16)> {
    let mut listeners = Vec::new();
    dump_tcp(1 << LISTEN, 0, |body| {
        listeners.extend(parse_listener(body))
    });
    listeners
}

/// The process among `pids` behind each socket, by inode. Every other open file is shown
/// to `other` as `(pid, descriptor, target)`.
pub fn owners(mut pids: Vec<u32>, mut other: impl FnMut(u32, &str, &str)) -> HashMap<u32, u32> {
    // A socket shared after a fork always goes to the same, older process.
    pids.sort_unstable();
    let mut owners = HashMap::new();
    for pid in pids {
        open_files(
            pid,
            |inode| {
                owners.entry(inode).or_insert(pid);
            },
            &mut other,
        );
    }
    owners
}

/// The open files of one process: each socket to `socket` by inode, and the rest to
/// `other` as `(pid, descriptor, target)`.
pub fn open_files(pid: u32, mut socket: impl FnMut(u32), other: &mut impl FnMut(u32, &str, &str)) {
    for fd in std::fs::read_dir(format!("/proc/{pid}/fd"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let target = std::fs::read_link(fd.path()).unwrap_or_default();
        let target = target.to_str().unwrap_or("");
        let inode = target
            .strip_prefix("socket:[")
            .and_then(|t| t.strip_suffix(']')?.parse().ok());
        if let Some(inode) = inode {
            socket(inode);
        } else if let Some(name) = fd.file_name().to_str() {
            other(pid, name, target);
        }
    }
}

/// `(received, sent)` bytes of each process's sockets since `before`. A socket not seen
/// then has moved all its bytes since.
pub fn moved(
    before: &[(Option<u32>, Socket)],
    now: &[(Option<u32>, Socket)],
) -> HashMap<u32, (u64, u64)> {
    let before: HashMap<(u32, u64), Socket> = before
        .iter()
        .map(|(_, s)| ((s.inode, s.cookie), *s))
        .collect();
    let mut moved: HashMap<u32, (u64, u64)> = HashMap::new();
    for (owner, socket) in now {
        let Some(pid) = owner else { continue };
        let (sent, received) = before
            .get(&(socket.inode, socket.cookie))
            .map_or((0, 0), |s| (s.sent, s.received));
        let sum = moved.entry(*pid).or_default();
        sum.0 += socket.received.saturating_sub(received);
        sum.1 += socket.sent.saturating_sub(sent);
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attribute(kind: u16, value: &[u8]) -> Vec<u8> {
        let mut a = ((4 + value.len()) as u16).to_ne_bytes().to_vec();
        a.extend(kind.to_ne_bytes());
        a.extend(value);
        a.resize(a.len().next_multiple_of(4), 0);
        a
    }

    fn socket_message(destination: [u8; 4], info_length: usize) -> Vec<u8> {
        let mut body = vec![0u8; DIAG_MESSAGE];
        body[0] = libc::AF_INET as u8;
        body[8..12].copy_from_slice(&[192, 168, 0, 2]);
        body[24..28].copy_from_slice(&destination);
        body[44..52].copy_from_slice(&7u64.to_ne_bytes());
        body[68..72].copy_from_slice(&99u32.to_ne_bytes());
        let mut info = vec![0u8; info_length];
        if info_length >= 136 {
            info[120..128].copy_from_slice(&500u64.to_ne_bytes());
            info[128..136].copy_from_slice(&900u64.to_ne_bytes());
        }
        body.extend(attribute(8, b"cubic\0"));
        body.extend(attribute(INET_DIAG_INFO, &info));
        body
    }

    #[test]
    fn socket_counters_from_any_tcp_info_length() {
        let want = Socket {
            inode: 99,
            cookie: 7,
            uid: 0,
            sent: 500,
            received: 900,
        };
        assert_eq!(parse_socket(&socket_message([1, 1, 1, 1], 136)), Some(want));
        assert_eq!(parse_socket(&socket_message([1, 1, 1, 1], 280)), Some(want));
        assert_eq!(parse_socket(&socket_message([1, 1, 1, 1], 104)), None);
        assert_eq!(parse_socket(&socket_message([127, 0, 0, 1], 136)), None);
        assert_eq!(parse_socket(&[2, 1]), None);
    }

    #[test]
    fn a_listener_gives_its_port() {
        let mut body = socket_message([0, 0, 0, 0], 0);
        body[4..6].copy_from_slice(&8080u16.to_be_bytes());
        assert_eq!(parse_listener(&body), Some((99, 8080)));
        assert_eq!(parse_listener(&[2, 1]), None);
    }

    #[test]
    fn a_dump_ends_at_done_and_reports_errors() {
        let message = |kind: i32, body: &[u8]| {
            let mut m = ((HEADER + body.len()) as u32).to_ne_bytes().to_vec();
            m.extend((kind as u16).to_ne_bytes());
            m.extend([0; 10]);
            m.extend(body);
            m
        };
        let mut data = message(99, &[1, 2, 3, 4]);
        data.extend(message(libc::NLMSG_DONE, &[0; 4]));
        let mut seen = Vec::new();
        assert!(messages(&data, &mut |b| seen.push(b.to_vec())).unwrap());
        assert_eq!(seen, [[1, 2, 3, 4]]);
        assert!(messages(
            &message(libc::NLMSG_ERROR, &(-1i32).to_ne_bytes()),
            &mut |_| {}
        )
        .is_err());
        assert!(!messages(&[9, 0, 0, 0], &mut |_| {}).unwrap());
    }

    fn route(table: u32, oif: u32, length: u8, priority: u32) -> Vec<u8> {
        let mut body = vec![
            libc::AF_INET as u8,
            length,
            0,
            0,
            252,
            0,
            0,
            libc::RTN_UNICAST,
            0,
            0,
            0,
            0,
        ];
        body.extend(attribute(RTA_TABLE, &table.to_ne_bytes()));
        body.extend(attribute(RTA_OIF, &oif.to_ne_bytes()));
        body.extend(attribute(RTA_PRIORITY, &priority.to_ne_bytes()));
        body
    }

    #[test]
    fn a_tunnel_default_in_a_policy_table_is_a_vpn() {
        let name = |i| Some(["", "wlan0", "eth0", "zcctun0", "tailscale0"][i as usize].to_string());
        let tunnel = |n: &str| n.ends_with("tun0") || n == "tailscale0";
        let parse = |v: &[Vec<u8>]| v.iter().filter_map(|b| parse_route(b)).collect::<Vec<_>>();
        let plain = [
            route(254, 1, 0, 600),
            route(254, 2, 0, 100),
            route(52, 4, 32, 0),
            route(254, 3, 8, 0),
        ];
        assert_eq!(
            pick(&parse(&plain), name, tunnel),
            Some(Route {
                interface: "eth0".into(),
                vpn: false
            })
        );
        let policy = [route(254, 1, 0, 600), route(105, 3, 0, 0)];
        assert_eq!(
            pick(&parse(&policy), name, tunnel),
            Some(Route {
                interface: "zcctun0".into(),
                vpn: true
            })
        );
        assert_eq!(pick(&[], name, tunnel), None);
    }
}
