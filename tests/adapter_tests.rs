use bandpill::net::adapter::{is_relevant_adapter, is_vpn_tunnel_adapter};

#[test]
fn test_loopback_filtered_in_all_modes() {
    assert!(!is_relevant_adapter(
        "Loopback Pseudo-Interface 1",
        "Software Loopback Interface 1",
        false,
        false,
        "physical"
    ));
    assert!(!is_relevant_adapter(
        "Loopback Pseudo-Interface 1",
        "Software Loopback Interface 1",
        false,
        false,
        "all"
    ));
}

#[test]
fn test_ndis_filters_filtered_in_all_modes() {
    // Bit 1 is_filter = true
    assert!(!is_relevant_adapter(
        "Wi-Fi",
        "Intel(R) Wi-Fi 6 AX201 160MHz",
        true,
        true,
        "physical"
    ));
    assert!(!is_relevant_adapter(
        "Wi-Fi",
        "Intel(R) Wi-Fi 6 AX201 160MHz",
        true,
        true,
        "all"
    ));

    // NDIS filter keywords in name/desc
    assert!(!is_relevant_adapter(
        "Wi-Fi-WFP Native MAC Layer LightWeight Filter-0000",
        "Intel(R) Wi-Fi 6 AX201 160MHz-WFP Native MAC Layer LightWeight Filter-0000",
        true,
        false,
        "physical"
    ));
    assert!(!is_relevant_adapter(
        "Wi-Fi-Npcap Packet Driver (NPCAP)-0000",
        "Intel(R) Wi-Fi 6 AX201 160MHz-Npcap Packet Driver (NPCAP)-0000",
        true,
        false,
        "physical"
    ));
    assert!(!is_relevant_adapter(
        "Wi-Fi-QoS Packet Scheduler-0000",
        "Intel(R) Wi-Fi 6 AX201 160MHz-QoS Packet Scheduler-0000",
        true,
        false,
        "physical"
    ));
    assert!(!is_relevant_adapter(
        "Local Area Connection* 9",
        "WAN Miniport (IP)",
        false,
        false,
        "physical"
    ));
}

#[test]
fn test_virtual_adapters_filtered_in_physical_mode() {
    assert!(!is_relevant_adapter(
        "vEthernet (WSL)",
        "Hyper-V Virtual Ethernet Adapter",
        false,
        false,
        "physical"
    ));
    assert!(!is_relevant_adapter(
        "DockerNAT",
        "Hyper-V Virtual Ethernet Adapter",
        false,
        false,
        "physical"
    ));
    assert!(!is_relevant_adapter(
        "Tailscale",
        "Tailscale Tunnel",
        false,
        false,
        "physical"
    ));
    assert!(!is_relevant_adapter(
        "VMware Network Adapter VMnet1",
        "VMware Virtual Ethernet Adapter",
        false,
        false,
        "physical"
    ));
    assert!(!is_relevant_adapter(
        "WireGuard Tunnel",
        "WireGuard Virtual Network Adapter",
        false,
        false,
        "physical"
    ));
}

#[test]
fn test_physical_adapters_allowed() {
    assert!(is_relevant_adapter(
        "Wi-Fi",
        "Intel(R) Wi-Fi 6 AX201 160MHz",
        true,
        false,
        "physical"
    ));
    assert!(is_relevant_adapter(
        "Ethernet",
        "Realtek Gaming 2.5GbE Family Controller",
        true,
        false,
        "physical"
    ));
    assert!(is_relevant_adapter(
        "Cellular",
        "Qualcomm Snapdragon X55 5G Modem",
        true,
        false,
        "physical"
    ));
}

#[test]
fn test_virtual_adapters_allowed_in_all_mode() {
    // Virtual adapters (other than loopback/pseudo/filters) are permitted when track_mode is "all"
    assert!(is_relevant_adapter(
        "vEthernet (WSL)",
        "Hyper-V Virtual Ethernet Adapter",
        false,
        false,
        "all"
    ));
    assert!(is_relevant_adapter(
        "Docker0",
        "Docker Virtual Interface",
        false,
        false,
        "all"
    ));
}

#[test]
fn test_vpn_tunnel_adapters_detected_for_double_count_prevention() {
    assert!(is_vpn_tunnel_adapter(
        "OpenVPN Connect DCO Adapter",
        "OpenVPN Data Channel Offload",
        false
    ));
    assert!(is_vpn_tunnel_adapter(
        "Local Area Connection",
        "TAP-Windows Adapter V9 for OpenVPN Connect",
        false
    ));
    assert!(is_vpn_tunnel_adapter(
        "Tailscale",
        "Tailscale Tunnel",
        false
    ));
    assert!(is_vpn_tunnel_adapter(
        "WireGuard",
        "Wintun Userspace Tunnel",
        false
    ));
    assert!(!is_vpn_tunnel_adapter(
        "Wi-Fi",
        "Intel(R) Wi-Fi 6 AX201 160MHz",
        true
    ));
    assert!(!is_vpn_tunnel_adapter(
        "vEthernet (WSL)",
        "Hyper-V Virtual Ethernet Adapter",
        false
    ));
}

#[test]
fn test_display_network_name_prefers_wifi_ssid() {
    use bandpill::datasaver::DataSaverManager;
    assert_eq!(
        DataSaverManager::resolve_display_network_name("Wi-Fi", "IdoomFibre_BEL_5"),
        "IdoomFibre_BEL_5"
    );
    assert_eq!(
        DataSaverManager::resolve_display_network_name("Wi-Fi", "Active Connection"),
        "Wi-Fi"
    );
    assert_eq!(
        DataSaverManager::resolve_display_network_name("Ethernet", "Network 2"),
        "Ethernet"
    );
    assert_eq!(
        DataSaverManager::resolve_display_network_name("None", "IdoomFibre_BEL_5"),
        "Offline"
    );
}
