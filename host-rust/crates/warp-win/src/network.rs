//! Native Win32 LAN/VPN IPv4 & physical MAC address enumeration for instant QR pairing and WoL.

use std::net::Ipv4Addr;

use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

/// Active host network snapshot used to populate QR pairing payloads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostNetworkInfo {
    pub ipv4_addresses: Vec<String>,
    pub primary_mac: String,
}

/// Enumerates active non-loopback IPv4 addresses (LAN, Wi-Fi, VPN/Tailscale) and primary MAC address
/// using `GetAdaptersAddresses` without spawning any subprocesses.
#[must_use]
pub fn enumerate_host_network() -> HostNetworkInfo {
    let mut info = enumerate_via_ip_helper().unwrap_or_default();

    // Fallback/prioritize the default-route interface IPv4 first if detected.
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0")
        && sock.connect("1.1.1.1:80").is_ok()
        && let Ok(std::net::SocketAddr::V4(v4)) = sock.local_addr()
    {
        let ip = *v4.ip();
        if !ip.is_loopback() && !ip.is_unspecified() {
            let ip_str = ip.to_string();
            info.ipv4_addresses.retain(|existing| existing != &ip_str);
            info.ipv4_addresses.insert(0, ip_str);
        }
    }

    if info.ipv4_addresses.is_empty() {
        info.ipv4_addresses.push("127.0.0.1".to_string());
    }
    info
}

fn enumerate_via_ip_helper() -> Option<HostNetworkInfo> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut buf_len = 16 * 1024u32;
    let mut buf = vec![0u8; buf_len as usize];

    for _ in 0..3 {
        let ptr = buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: `ptr` points to a writable buffer of size `buf_len`.
        let rc =
            unsafe { GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(ptr), &mut buf_len) };
        if rc == NO_ERROR.0 {
            return Some(parse_adapter_list(ptr));
        }
        if rc == ERROR_BUFFER_OVERFLOW.0 {
            buf.resize(buf_len as usize, 0);
            continue;
        }
        return None;
    }
    None
}

fn parse_adapter_list(head: *const IP_ADAPTER_ADDRESSES_LH) -> HostNetworkInfo {
    let mut out = HostNetworkInfo::default();
    let mut cur = head;
    // Software loopback interface type (`IF_TYPE_SOFTWARE_LOOPBACK = 24`).
    const IF_TYPE_LOOPBACK: u32 = 24;

    while !cur.is_null() {
        // SAFETY: Linked list nodes remain valid inside `buf` owned by caller.
        let adapter = unsafe { &*cur };
        cur = adapter.Next;

        if adapter.OperStatus != IfOperStatusUp || adapter.IfType == IF_TYPE_LOOPBACK {
            continue;
        }

        let mut unicast = adapter.FirstUnicastAddress;
        let mut adapter_has_valid_ip = false;
        while !unicast.is_null() {
            // SAFETY: Unicast address list belongs to `buf`.
            let ua = unsafe { &*unicast };
            unicast = ua.Next;
            let sa = ua.Address.lpSockaddr;
            if sa.is_null() {
                continue;
            }
            // SAFETY: `GetAdaptersAddresses(AF_INET)` yields `SOCKADDR_IN` for IPv4 entries.
            let family = unsafe { (*sa).sa_family };
            if family == AF_INET {
                let sin = unsafe { &*(sa.cast::<SOCKADDR_IN>()) };
                let octets = unsafe { sin.sin_addr.S_un.S_un_b };
                let ip = Ipv4Addr::new(octets.s_b1, octets.s_b2, octets.s_b3, octets.s_b4);
                // Skip loopback (127/8) and APIPA link-local (169.254/16).
                if !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() {
                    let s = ip.to_string();
                    if !out.ipv4_addresses.contains(&s) {
                        out.ipv4_addresses.push(s);
                    }
                    adapter_has_valid_ip = true;
                }
            }
        }

        if adapter_has_valid_ip && out.primary_mac.is_empty() && adapter.PhysicalAddressLength == 6
        {
            let m = &adapter.PhysicalAddress[..6];
            if m.iter().any(|&b| b != 0) {
                out.primary_mac = format!(
                    "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                    m[0], m[1], m[2], m[3], m[4], m[5]
                );
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_at_least_one_ipv4_without_panicking() {
        let info = enumerate_host_network();
        assert!(!info.ipv4_addresses.is_empty());
    }
}
