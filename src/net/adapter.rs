use std::ffi::c_void;
use std::ptr;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};

pub const VIRTUAL_KEYWORDS: &[&str] = &[
    "loopback",
    "pseudo",
    "wsl",
    "hyper-v",
    "vethernet",
    "virtual",
    "vmware",
    "vbox",
    "docker",
    "tailscale",
    "zerotier",
    "wireguard",
    "openvpn",
    "tap-windows",
    "wintun",
    "nordlynx",
    "protonvpn",
    "mullvad",
    "cloudflare warp",
    "wan miniport",
    "kernel debug",
    "teredo",
    "6to4",
    "ip-https",
];

pub const VPN_TUNNEL_KEYWORDS: &[&str] = &[
    "tailscale",
    "zerotier",
    "wireguard",
    "openvpn",
    "tap-windows",
    "wintun",
    "nordlynx",
    "protonvpn",
    "mullvad",
    "cloudflare warp",
    "tunnel",
];

pub fn is_vpn_tunnel_adapter(name: &str, description: &str, is_hardware: bool) -> bool {
    if is_hardware {
        return false;
    }
    let ln = name.to_lowercase();
    let ld = description.to_lowercase();
    VPN_TUNNEL_KEYWORDS
        .iter()
        .any(|&kw| ln.contains(kw) || ld.contains(kw))
}

pub const FILTER_KEYWORDS: &[&str] = &[
    "filter",
    "packet scheduler",
    "npcap",
    "lightweight",
    "wfp native mac",
    "wfp 802.3 mac",
    "vmswitch extension",
];

#[derive(Debug, Clone)]
pub struct AdapterInfo {
    pub luid: u64,
    pub name: String,
    pub description: String,
    pub bytes_sent: u64,
    pub bytes_recv: u64,
    pub is_up: bool,
    pub is_hardware: bool,
    pub is_filter: bool,
}

pub fn is_relevant_adapter(
    name: &str,
    description: &str,
    is_hardware: bool,
    is_filter: bool,
    track_mode: &str,
) -> bool {
    // 1. Any NDIS filter module MUST ALWAYS be excluded.
    // NDIS filter drivers clone packets passing through underlying adapters and multiply deltas.
    if is_filter {
        return false;
    }

    let lower_name = name.to_lowercase();
    let lower_desc = description.to_lowercase();

    // 2. Reject known filter keywords in name/description even if OS bit is unset
    for &kw in FILTER_KEYWORDS {
        if lower_name.contains(kw) || lower_desc.contains(kw) {
            return false;
        }
    }

    // 3. Reject loopback, pseudo, kernel debug, and WAN miniports in all modes
    if lower_name.contains("loopback")
        || lower_desc.contains("loopback")
        || lower_name.contains("pseudo")
        || lower_desc.contains("pseudo")
        || lower_name.contains("wan miniport")
        || lower_desc.contains("wan miniport")
        || lower_name.contains("kernel debug")
        || lower_desc.contains("kernel debug")
        || lower_name.contains("teredo")
        || lower_desc.contains("teredo")
        || lower_name.contains("6to4")
        || lower_desc.contains("6to4")
        || lower_name.contains("ip-https")
        || lower_desc.contains("ip-https")
    {
        return false;
    }

    // 4. In "physical" mode, only true hardware interfaces (Wi-Fi, physical Ethernet, LTE/5G) are permitted
    if track_mode == "physical" {
        if !is_hardware {
            return false;
        }

        for &kw in VIRTUAL_KEYWORDS {
            if lower_name.contains(kw) || lower_desc.contains(kw) {
                return false;
            }
        }
    }

    true
}

pub fn get_network_adapters() -> Vec<AdapterInfo> {
    let mut adapters = Vec::new();
    let mut table_ptr: *mut MIB_IF_TABLE2 = ptr::null_mut();

    unsafe {
        if GetIfTable2(&mut table_ptr).is_err() || table_ptr.is_null() {
            return adapters;
        }

        let num_entries = (*table_ptr).NumEntries as usize;
        let table_slice = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), num_entries);

        for row in table_slice {
            let flags = row.InterfaceAndOperStatusFlags._bitfield;
            let is_hw = (flags & 0x01) != 0;
            let is_filter = (flags & 0x02) != 0;

            // Never include NDIS filter module rows
            if is_filter {
                continue;
            }

            let name = wide_buf_to_string(&row.Alias);
            let description = wide_buf_to_string(&row.Description);
            let is_up = row.OperStatus.0 == 1; // 1 = IfOperStatusUp

            let lower_name = name.to_lowercase();
            let lower_desc = description.to_lowercase();

            // Additional safety against filter drivers
            if FILTER_KEYWORDS
                .iter()
                .any(|&kw| lower_name.contains(kw) || lower_desc.contains(kw))
            {
                continue;
            }

            adapters.push(AdapterInfo {
                luid: row.InterfaceLuid.Value,
                name,
                description,
                bytes_sent: row.OutOctets,
                bytes_recv: row.InOctets,
                is_up,
                is_hardware: is_hw,
                is_filter,
            });
        }

        FreeMibTable(table_ptr as *const c_void);
    }

    adapters
}

pub fn wide_buf_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}
