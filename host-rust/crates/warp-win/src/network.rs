//! Native Win32 LAN/VPN IPv4, physical MAC address enumeration, and Windows Firewall rule management.

use std::net::Ipv4Addr;

use windows::Win32::Foundation::{CloseHandle, ERROR_BUFFER_OVERFLOW, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{PCWSTR, PWSTR};

use crate::{command_no_window, from_wide_nul, to_wide};

const FW_RULE_TCP_CTRL: &str = "WarpStation Control TCP";
const FW_RULE_UDP_MEDIA: &str = "WarpStation Media UDP";
const FW_RULE_UDP_DISC: &str = "WarpStation Discovery UDP";

/// Active host network snapshot used to populate QR pairing payloads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostNetworkInfo {
    pub ipv4_addresses: Vec<String>,
    pub primary_mac: String,
}

/// Returns `true` when an adapter name/description looks like a local hypervisor/container bridge
/// (WSL, Hyper-V vEthernet, VirtualBox, VMware, Docker) that phones on Wi-Fi cannot reach.
#[must_use]
pub fn is_virtual_bridge_adapter(name_or_desc: &str) -> bool {
    let lower = name_or_desc.to_ascii_lowercase();
    [
        "vethernet",
        "wsl",
        "hyper-v",
        "virtualbox",
        "vbox",
        "vmware",
        "vmnet",
        "docker",
        "loopback",
        "bluetooth",
        "npcap",
        "km-test",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

/// Enumerates active non-loopback IPv4 addresses (LAN, Wi-Fi, VPN/Tailscale) and primary MAC address
/// using `GetAdaptersAddresses` without spawning any subprocesses.
/// Excludes virtual bridge NICs (WSL/Hyper-V/VMware/Docker) unless no real LAN/VPN address exists,
/// and caps to 3 addresses so QR pairing codes remain compact and fast to scan.
#[must_use]
pub fn enumerate_host_network() -> HostNetworkInfo {
    let mut info = enumerate_via_ip_helper().unwrap_or_default();

    // Prioritize the default-route interface IPv4 first if detected.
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

    info.ipv4_addresses.truncate(3);
    if info.ipv4_addresses.is_empty() {
        info.ipv4_addresses.push("127.0.0.1".to_string());
    }
    info
}

/// Checks whether WarpStation's inbound Windows Firewall rule exists without spawning any visible window.
#[must_use]
pub fn is_firewall_allowed() -> bool {
    let Ok(out) = command_no_window("netsh")
        .args([
            "advfirewall",
            "firewall",
            "show",
            "rule",
            &format!("name={FW_RULE_TCP_CTRL}"),
        ])
        .output()
    else {
        return false;
    };
    out.status.success()
}

/// Adds inbound Windows Firewall rules for TCP control, UDP media, and UDP LAN discovery.
/// Runs silently when elevated; triggers a single UAC prompt (`netsh`) when running as standard user.
pub fn ensure_firewall_rules(
    control_port: u16,
    media_port: u16,
    discovery_port: u16,
) -> Result<String, String> {
    let rules = [
        (FW_RULE_TCP_CTRL, "TCP", control_port),
        (FW_RULE_UDP_MEDIA, "UDP", media_port),
        (FW_RULE_UDP_DISC, "UDP", discovery_port),
    ];

    // Try non-elevated first (succeeds immediately if app is already elevated).
    let mut all_ok = true;
    for (name, proto, port) in rules {
        let _ = command_no_window("netsh")
            .args([
                "advfirewall",
                "firewall",
                "delete",
                "rule",
                &format!("name={name}"),
            ])
            .output();
        let added = command_no_window("netsh")
            .args([
                "advfirewall",
                "firewall",
                "add",
                "rule",
                &format!("name={name}"),
                "dir=in",
                "action=allow",
                &format!("protocol={proto}"),
                &format!("localport={port}"),
                "profile=any",
            ])
            .output()
            .is_ok_and(|o| o.status.success());
        if !added {
            all_ok = false;
            break;
        }
    }
    if all_ok {
        return Ok(format!(
            "Windows Firewall rules added (TCP {control_port}, UDP {media_port}/{discovery_port})"
        ));
    }

    // Request single UAC elevation for the chained netsh batch and wait for its exit code.
    let commands: Vec<String> = rules
        .iter()
        .map(|(name, proto, port)| {
            format!(
                "(netsh advfirewall firewall delete rule name=\"{name}\" >nul 2>&1 & netsh advfirewall firewall add rule name=\"{name}\" dir=in action=allow protocol={proto} localport={port} profile=any)"
            )
        })
        .collect();
    let batch = commands.join(" && ");

    let verb = to_wide("runas");
    let file = to_wide("cmd.exe");
    let params = to_wide(&format!("/C {batch}"));
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `sei` references live NUL-terminated UTF-16 strings and receives `hProcess` when successful.
    if unsafe { ShellExecuteExW(&mut sei) }.is_err() {
        return Err("Windows Firewall UAC prompt was cancelled or failed".to_string());
    }
    if !sei.hProcess.is_invalid() {
        // SAFETY: Waiting up to 30s for elevated `cmd.exe /C netsh ...` completion and closing handle.
        let _ = unsafe { WaitForSingleObject(sei.hProcess, 30_000) };
        let mut exit_code = 1u32;
        let got_exit = unsafe { GetExitCodeProcess(sei.hProcess, &mut exit_code) }.is_ok();
        let _ = unsafe { CloseHandle(sei.hProcess) };
        if !got_exit || exit_code != 0 {
            return Err(format!(
                "Windows Firewall update failed (exit code {exit_code})"
            ));
        }
    }
    Ok(format!(
        "Windows Firewall rules added (TCP {control_port}, UDP {media_port}/{discovery_port})"
    ))
}

unsafe fn pwstr_to_string(ptr: PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    // SAFETY: Caller guarantees `ptr` is a valid null-terminated UTF-16 string inside Windows buffer.
    unsafe {
        while *ptr.0.add(len) != 0 && len < 4096 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr.0, len);
        from_wide_nul(slice)
    }
}

fn enumerate_via_ip_helper() -> Option<HostNetworkInfo> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut buf_len = 16 * 1024u32;
    let mut buf = vec![0u64; (buf_len as usize).div_ceil(size_of::<u64>())];

    for _ in 0..3 {
        let ptr = buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: `buf` is 8-byte aligned and holds at least `buf_len` writable bytes.
        let rc =
            unsafe { GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(ptr), &mut buf_len) };
        if rc == NO_ERROR.0 {
            return Some(parse_adapter_list(ptr));
        }
        if rc == ERROR_BUFFER_OVERFLOW.0 {
            buf.resize((buf_len as usize).div_ceil(size_of::<u64>()), 0);
            buf_len = (buf.len() * size_of::<u64>()) as u32;
            continue;
        }
        return None;
    }
    None
}

fn parse_adapter_list(head: *const IP_ADAPTER_ADDRESSES_LH) -> HostNetworkInfo {
    let mut primary = HostNetworkInfo::default();
    let mut fallback_virtual = HostNetworkInfo::default();
    let mut cur = head;
    const IF_TYPE_LOOPBACK: u32 = 24;

    while !cur.is_null() {
        // SAFETY: Linked list nodes remain valid inside `buf` owned by caller.
        let adapter = unsafe { &*cur };
        cur = adapter.Next;

        if adapter.OperStatus != IfOperStatusUp || adapter.IfType == IF_TYPE_LOOPBACK {
            continue;
        }

        // SAFETY: FriendlyName and Description pointers are owned by the Windows adapter buffer.
        let friendly = unsafe { pwstr_to_string(adapter.FriendlyName) };
        let desc = unsafe { pwstr_to_string(adapter.Description) };
        let is_virt = is_virtual_bridge_adapter(&friendly) || is_virtual_bridge_adapter(&desc);
        let target = if is_virt {
            &mut fallback_virtual
        } else {
            &mut primary
        };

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
                    if !target.ipv4_addresses.contains(&s) {
                        target.ipv4_addresses.push(s);
                    }
                    adapter_has_valid_ip = true;
                }
            }
        }

        if adapter_has_valid_ip
            && target.primary_mac.is_empty()
            && adapter.PhysicalAddressLength == 6
        {
            let m = &adapter.PhysicalAddress[..6];
            if m.iter().any(|&b| b != 0) {
                target.primary_mac = format!(
                    "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                    m[0], m[1], m[2], m[3], m[4], m[5]
                );
            }
        }
    }

    if primary.ipv4_addresses.is_empty() {
        fallback_virtual
    } else {
        primary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_at_least_one_ipv4_without_panicking() {
        let info = enumerate_host_network();
        assert!(!info.ipv4_addresses.is_empty());
        assert!(info.ipv4_addresses.len() <= 3);
    }

    #[test]
    fn virtual_bridge_adapter_filter_identifies_hypervisors() {
        assert!(is_virtual_bridge_adapter(
            "vEthernet (WSL (Hyper-V firewall))"
        ));
        assert!(is_virtual_bridge_adapter(
            "VMware Virtual Ethernet Adapter for VMnet8"
        ));
        assert!(is_virtual_bridge_adapter(
            "VirtualBox Host-Only Ethernet Adapter"
        ));
        assert!(!is_virtual_bridge_adapter("Wi-Fi"));
        assert!(!is_virtual_bridge_adapter("Tailscale Tunnel"));
    }
}
