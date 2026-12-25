//! Network interfaces: the real ones and the tunnels.

use super::{names, number, text};
use crate::system::{health, netlink};
use perch_proto::{Link, LinkKind};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use zbus::zvariant::OwnedObjectPath;

const IFF_UP: u32 = 1;
const ARPHRD_ETHER: u32 = 1;

/// `None` for loopback, bridges, container pairs and other plumbing.
fn kind(dir: &Path) -> Option<LinkKind> {
    let uevent = text(dir.join("uevent")).unwrap_or_default();
    let devtype = uevent.lines().find_map(|l| l.strip_prefix("DEVTYPE="));
    if dir.join("device").exists() {
        return Some(
            if dir.join("wireless").exists() || dir.join("phy80211").exists() {
                LinkKind::Wifi
            } else if devtype != Some("wwan") && number(dir.join("type")) == Some(ARPHRD_ETHER) {
                LinkKind::Ethernet
            } else {
                LinkKind::Other
            },
        );
    }
    // A tap plugged into a bridge is a virtual machine's cable, not a tunnel.
    let plugged = dir.join("master").exists() || dir.join("brport").exists();
    (netlink::tunnel_device(dir) && !plugged).then_some(LinkKind::Vpn)
}

fn up(dir: &Path) -> bool {
    match text(dir.join("operstate")).as_deref() {
        Some("up") => true,
        // Tunnels do not say; being switched on is all there is.
        Some("unknown") => text(dir.join("flags"))
            .and_then(|f| u32::from_str_radix(f.trim_start_matches("0x"), 16).ok())
            .is_some_and(|f| f & IFF_UP != 0),
        _ => false,
    }
}

pub fn links(
    class: &Path,
    then: &HashMap<String, (u64, u64)>,
    now: &HashMap<String, (u64, u64)>,
    seconds: f64,
    mut addresses: HashMap<String, Vec<String>>,
    mut wifi_speed: impl FnMut(&str) -> Option<u32>,
) -> Vec<Link> {
    let mut links: Vec<Link> = names(class)
        .into_iter()
        .filter_map(|name| {
            let dir = class.join(&name);
            let kind = kind(&dir)?;
            let up = up(&dir);
            let count = now.get(&name).copied().unwrap_or_default();
            let old = then.get(&name).copied().unwrap_or(count);
            let rate = |new: u64, old: u64| new.saturating_sub(old) as f64 / seconds;
            let speed_mbps = match kind {
                LinkKind::Wifi if up => wifi_speed(&name),
                // A tunnel's speed is made up.
                LinkKind::Ethernet if up => number::<i64>(dir.join("speed"))
                    .and_then(|s| u32::try_from(s).ok())
                    .filter(|&s| s > 0 && s < 1_000_000),
                _ => None,
            };
            Some(Link {
                kind,
                up,
                down_rate: rate(count.0, old.0),
                up_rate: rate(count.1, old.1),
                down_total: count.0,
                up_total: count.1,
                speed_mbps,
                addresses: addresses.remove(&name).unwrap_or_default(),
                mac: text(dir.join("address"))
                    .filter(|m| m.bytes().any(|b| b.is_ascii_hexdigit() && b != b'0')),
                name,
            })
        })
        .collect();
    let rank = |k| match k {
        LinkKind::Wifi => 0,
        LinkKind::Ethernet => 1,
        LinkKind::Vpn => 2,
        LinkKind::Other => 3,
    };
    links.sort_by_key(|l| (!l.up, rank(l.kind)));
    links
}

/// IPv4 and IPv6 addresses by interface, without the link-local ones.
pub fn addresses() -> HashMap<String, Vec<String>> {
    let mut found: Vec<(String, IpAddr)> = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: the list is walked while it is alive and freed once, and each address is
    // read as the type its family says it is.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return HashMap::new();
        }
        let mut entry = list;
        while let Some(interface) = entry.as_ref() {
            entry = interface.ifa_next;
            let Some(address) = interface.ifa_addr.as_ref() else {
                continue;
            };
            let ip: IpAddr = match i32::from(address.sa_family) {
                libc::AF_INET => {
                    let v4 = &*interface.ifa_addr.cast::<libc::sockaddr_in>();
                    Ipv4Addr::from(v4.sin_addr.s_addr.to_ne_bytes()).into()
                }
                libc::AF_INET6 => {
                    let v6 = &*interface.ifa_addr.cast::<libc::sockaddr_in6>();
                    let ip = Ipv6Addr::from(v6.sin6_addr.s6_addr);
                    if ip.segments()[0] & 0xffc0 == 0xfe80 {
                        continue;
                    }
                    ip.into()
                }
                _ => continue,
            };
            let name = std::ffi::CStr::from_ptr(interface.ifa_name);
            found.push((name.to_string_lossy().into_owned(), ip));
        }
        libc::freeifaddrs(list);
    }
    found.sort_by_key(|(_, ip)| ip.is_ipv6());
    let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
    for (name, ip) in found {
        by_name.entry(name).or_default().push(ip.to_string());
    }
    by_name
}

/// The speed of a Wi-Fi link, which only NetworkManager will say without privileges.
#[derive(Default)]
pub struct WifiSpeeds(Option<Option<zbus::blocking::Connection>>);

impl WifiSpeeds {
    pub fn of(&mut self, interface: &str) -> Option<u32> {
        let bus = self.0.get_or_insert_with(health::system_bus).as_ref()?;
        let reply = bus
            .call_method(
                Some(health::NM),
                "/org/freedesktop/NetworkManager",
                Some(health::NM),
                "GetDeviceByIpIface",
                &interface,
            )
            .ok()?;
        let device: OwnedObjectPath = reply.body().deserialize().ok()?;
        let wireless = "org.freedesktop.NetworkManager.Device.Wireless";
        let kilobits: u32 = health::property(bus, device.as_str(), wireless, "Bitrate")?;
        Some(kilobits / 1000).filter(|&mbps| mbps > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Tree;
    use super::*;

    #[test]
    fn real_interfaces_and_tunnels_but_no_plumbing() {
        let tree = Tree::new(
            "net",
            &[
                ("lo/type", "772\n"),
                ("wlan0/type", "1\n"),
                ("wlan0/device/x", ""),
                ("wlan0/wireless/x", ""),
                ("wlan0/operstate", "up\n"),
                ("wlan0/address", "02:00:00:00:00:01\n"),
                ("enp1s0/type", "1\n"),
                ("enp1s0/device/x", ""),
                ("enp1s0/operstate", "down\n"),
                ("enp1s0/speed", "-1\n"),
                ("enp1s0/address", "02:00:00:00:00:02\n"),
                ("tun0/type", "65534\n"),
                ("tun0/tun_flags", "0x1\n"),
                ("tun0/operstate", "unknown\n"),
                ("tun0/flags", "0x1091\n"),
                ("tun0/speed", "10000\n"),
                ("tun0/address", "\n"),
                ("wg0/type", "65534\n"),
                ("wg0/uevent", "DEVTYPE=wireguard\n"),
                ("wg0/operstate", "down\n"),
                ("docker0/type", "1\n"),
                ("docker0/bridge/x", ""),
                ("veth1/type", "1\n"),
                ("vnet0/type", "1\n"),
                ("vnet0/tun_flags", "0x2\n"),
                ("vnet0/master/x", ""),
            ],
        );
        let then = HashMap::from([("wlan0".to_owned(), (1000, 100))]);
        let now = HashMap::from([
            ("wlan0".to_owned(), (3000, 100)),
            ("tun0".to_owned(), (50, 60)),
        ]);
        let addresses = HashMap::from([("wlan0".to_owned(), vec!["192.0.2.10".to_owned()])]);
        let found = links(tree.path(), &then, &now, 2.0, addresses, |_| Some(866));
        let names: Vec<_> = found
            .iter()
            .map(|l| (l.name.as_str(), l.kind, l.up))
            .collect();
        assert_eq!(
            names,
            [
                ("wlan0", LinkKind::Wifi, true),
                ("tun0", LinkKind::Vpn, true),
                ("enp1s0", LinkKind::Ethernet, false),
                ("wg0", LinkKind::Vpn, false),
            ]
        );
        assert_eq!(
            found[0],
            Link {
                name: "wlan0".into(),
                kind: LinkKind::Wifi,
                up: true,
                down_rate: 1000.0,
                up_rate: 0.0,
                down_total: 3000,
                up_total: 100,
                speed_mbps: Some(866),
                addresses: vec!["192.0.2.10".into()],
                mac: Some("02:00:00:00:00:01".into()),
            }
        );
        // New since the last reading, and no made-up speed or empty address.
        assert_eq!((found[1].down_rate, found[1].speed_mbps), (0.0, None));
        assert_eq!(found[1].mac, None);
    }

    #[test]
    fn loopback_has_an_address_to_list() {
        let found = addresses();
        let loopback = found.get("lo").cloned().unwrap_or_default();
        assert!(loopback.iter().any(|a| a == "127.0.0.1"), "{loopback:?}");
    }
}
