//! mDNS / DNS-SD (`_warpstation._udp.local.`) discovery metadata and Wake-on-LAN magic packets.

use std::collections::BTreeMap;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::{DEFAULT_CONTROL_PORT, DEFAULT_MEDIA_PORT, PROTOCOL_VERSION, ProtoError};

/// mDNS / DNS-SD service type advertised by the Windows Host.
pub const MDNS_SERVICE_TYPE: &str = "_warpstation._udp.local.";

/// Magic UDP probe payload sent by Android clients to discover LAN hosts immediately.
pub const LAN_DISCOVERY_PROBE_MAGIC: &[u8] = b"WARP_DISCOVER_V1";

/// Compact UDP LAN discovery response emitted by the Windows Host on port `48102`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanDiscoveryBeacon {
    pub host_uuid: String,
    pub host_name: String,
    pub protocol_version: u8,
    pub control_port: u16,
    pub media_port: u16,
    pub mac_address: String,
    pub busy: bool,
    pub addresses: Vec<String>,
}

/// Discovered Windows Host metadata carried over mDNS TXT records or manual entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredHost {
    pub host_uuid: String,
    pub host_name: String,
    pub protocol_version: u8,
    pub control_port: u16,
    pub media_port: u16,
    pub mac_address: String,
    pub busy: bool,
    pub addresses: Vec<IpAddr>,
}

impl DiscoveredHost {
    /// Builds mDNS TXT record key/value properties for service advertisement.
    #[must_use]
    pub fn to_txt_properties(&self) -> BTreeMap<String, String> {
        let mut props = BTreeMap::new();
        props.insert("ver".to_string(), self.protocol_version.to_string());
        props.insert("uuid".to_string(), self.host_uuid.clone());
        props.insert("name".to_string(), self.host_name.clone());
        props.insert("ctrl".to_string(), self.control_port.to_string());
        props.insert("media".to_string(), self.media_port.to_string());
        props.insert("mac".to_string(), self.mac_address.clone());
        props.insert(
            "busy".to_string(),
            if self.busy { "1" } else { "0" }.to_string(),
        );
        props
    }

    /// Parses a `DiscoveredHost` from mDNS TXT record properties and resolved IPs.
    pub fn from_txt_properties(
        props: &BTreeMap<String, String>,
        addresses: Vec<IpAddr>,
    ) -> Result<Self, ProtoError> {
        let host_uuid = props
            .get("uuid")
            .cloned()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ProtoError::InvalidArgument("missing `uuid` TXT property".into()))?;
        let host_name = props
            .get("name")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "WarpStation Host".to_string());
        let protocol_version = props
            .get("ver")
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(PROTOCOL_VERSION);
        let control_port = props
            .get("ctrl")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(DEFAULT_CONTROL_PORT);
        let media_port = props
            .get("media")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(DEFAULT_MEDIA_PORT);
        let mac_address = props.get("mac").cloned().unwrap_or_default();
        let busy = props.get("busy").is_some_and(|v| v == "1" || v == "true");

        Ok(Self {
            host_uuid,
            host_name,
            protocol_version,
            control_port,
            media_port,
            mac_address,
            busy,
            addresses,
        })
    }
}

/// Parses a MAC address formatted as `AA:BB:CC:DD:EE:FF`, `AA-BB-CC-DD-EE-FF`, or `AABBCCDDEEFF`.
pub fn parse_mac_address(input: &str) -> Result<[u8; 6], ProtoError> {
    let cleaned: String = input
        .chars()
        .filter(|c| !matches!(c, ':' | '-' | '.' | ' '))
        .collect();
    if cleaned.len() != 12 {
        return Err(ProtoError::InvalidMacAddress(input.to_string()));
    }
    let bytes = crate::decode_hex(&cleaned)
        .map_err(|_| ProtoError::InvalidMacAddress(input.to_string()))?;
    let mut mac = [0u8; 6];
    mac.copy_from_slice(&bytes);
    Ok(mac)
}

/// Formats a 6-byte MAC address as uppercase colon-separated hex (`AA:BB:CC:DD:EE:FF`).
#[must_use]
pub fn format_mac_address(mac: [u8; 6]) -> String {
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
    )
}

/// Builds a standard 102-byte Wake-on-LAN Magic Packet (`6 x 0xFF` + `16 x MAC`).
#[must_use]
pub fn build_wol_magic_packet(mac: [u8; 6]) -> [u8; 102] {
    let mut pkt = [0xFFu8; 102];
    for i in 0..16 {
        let start = 6 + i * 6;
        pkt[start..start + 6].copy_from_slice(&mac);
    }
    pkt
}
