use qrcode::render::svg;
use qrcode::QrCode;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneBridgeMode {
    WifiQr,
    UsbBridge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneSessionInfo {
    pub mode: PhoneBridgeMode,
    pub url: String,
    pub qr_svg: String,
    pub token: String,
    pub port: u16,
    pub lan_ip: Option<String>,
    pub device_serial: Option<String>,
    pub phone_connected: bool,
    pub native_stream: bool,
    pub viewer_ws_url: Option<String>,
}

/// Generates a cryptographically random 128-bit session token encoded as 32 uppercase hex characters.
pub fn generate_session_token() -> String {
    const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    let mut out = String::with_capacity(32);
    for b in bytes {
        out.push(HEX_UPPER[(b >> 4) as usize] as char);
        out.push(HEX_UPPER[(b & 0x0F) as usize] as char);
    }
    out
}

fn is_virtual_adapter_name(adapter_name: &str) -> bool {
    let lower = adapter_name.to_ascii_lowercase();
    const VIRTUAL_KEYWORDS: &[&str] = &[
        "vethernet",
        "wsl",
        "hyper-v",
        "docker",
        "vmware",
        "vmnet",
        "virtualbox",
        "vbox",
        "tailscale",
        "zerotier",
        "loopback",
        "teredo",
        "isatap",
        "hamachi",
        "radmin",
        "wireguard",
        "nordlynx",
        "proton",
        "wintun",
        "tap-windows",
        "openvpn",
        "bluetooth",
        "npcap",
        "virtual",
        "pseudo",
        "utun",
    ];
    VIRTUAL_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

fn is_cgnat(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 100 && (64..=127).contains(&b)
}

fn is_rfc1918(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168)
}

fn score_lan_candidate(adapter_name: &str, ip: Ipv4Addr) -> Option<i32> {
    if ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_documentation()
        || is_cgnat(ip)
    {
        return None;
    }

    if is_virtual_adapter_name(adapter_name) {
        return None;
    }

    let mut score = 0;
    let [a, b, _, _] = ip.octets();
    if a == 192 && b == 168 {
        score += 45;
    } else if a == 10 {
        score += 35;
    } else if a == 172 && (16..=31).contains(&b) {
        score += 30;
    } else if is_rfc1918(ip) {
        score += 25;
    } else {
        score += 5;
    }

    let lower = adapter_name.to_ascii_lowercase();
    if lower.contains("wi-fi")
        || lower.contains("wifi")
        || lower.contains("wlan")
        || lower.contains("wireless")
    {
        score += 55;
    } else if lower.contains("ethernet")
        || lower.contains("local area connection")
        || lower.starts_with("eth")
        || lower.starts_with("en0")
        || lower.starts_with("en1")
    {
        score += 50;
    }

    Some(score)
}

/// Selects the best private LAN IPv4 address from `(adapter_name, IpAddr)` candidates,
/// skipping loopback, link-local/APIPA, multicast, unspecified, CGNAT, and virtual adapters.
pub fn pick_best_lan_ipv4(candidates: &[(&str, IpAddr)]) -> Option<Ipv4Addr> {
    candidates
        .iter()
        .filter_map(|(name, addr)| match *addr {
            IpAddr::V4(v4) => score_lan_candidate(name, v4).map(|score| (score, v4)),
            IpAddr::V6(_) => None,
        })
        .max_by_key(|(score, _)| *score)
        .map(|(_, ip)| ip)
}

/// Detects the machine's best LAN IPv4 address for local Wi-Fi QR phone camera pairing.
pub fn detect_lan_ipv4() -> Option<Ipv4Addr> {
    if let Ok(ifaces) = local_ip_address::list_afinet_netifas() {
        let borrowed: Vec<(&str, IpAddr)> = ifaces
            .iter()
            .map(|(name, ip)| (name.as_str(), *ip))
            .collect();
        if let Some(ip) = pick_best_lan_ipv4(&borrowed) {
            return Some(ip);
        }
    }

    if let Ok(ip) = local_ip_address::local_ip() {
        return pick_best_lan_ipv4(&[("default", ip)]);
    }

    None
}

/// Renders a crisp, high-contrast SVG QR code for the given pairing URL.
pub fn render_qr_svg(url: &str) -> Result<String, String> {
    if url.trim().is_empty() {
        return Err("QR URL cannot be empty".to_string());
    }
    let code = QrCode::new(url.as_bytes())
        .map_err(|e| format!("Failed to encode SmartCast pairing QR code: {e}"))?;
    let svg_markup = code
        .render::<svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .dark_color(svg::Color("#0F172A"))
        .light_color(svg::Color("#FFFFFF"))
        .build();
    // Strip leading `<?xml ...?>` prolog so the SVG embeds cleanly in HTML5 DOM and starts with `<svg`.
    let clean_svg = match svg_markup.find("<svg") {
        Some(idx) => svg_markup[idx..].trim().to_string(),
        None => svg_markup.trim().to_string(),
    };
    Ok(clean_svg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    #[test]
    fn test_pick_best_lan_ipv4_skips_loopback_apipa_and_virtual_adapters() {
        let candidates: Vec<(&str, IpAddr)> = vec![
            (
                "Loopback Pseudo-Interface 1",
                IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
            ),
            ("Ethernet 2", IpAddr::V4(Ipv4Addr::new(169, 254, 10, 5))),
            ("vEthernet (WSL)", IpAddr::V4(Ipv4Addr::new(172, 24, 0, 1))),
            ("DockerNAT", IpAddr::V4(Ipv4Addr::new(10, 0, 75, 1))),
            ("Tailscale", IpAddr::V4(Ipv4Addr::new(100, 101, 20, 4))),
            ("Wi-Fi", IpAddr::V6(Ipv6Addr::LOCALHOST)),
            ("Wi-Fi", IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42))),
        ];

        assert_eq!(
            pick_best_lan_ipv4(&candidates),
            Some(Ipv4Addr::new(192, 168, 1, 42))
        );

        let only_virtual: Vec<(&str, IpAddr)> = vec![
            ("Loopback", IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))),
            (
                "VMware Network Adapter VMnet8",
                IpAddr::V4(Ipv4Addr::new(192, 168, 159, 1)),
            ),
            (
                "VirtualBox Host-Only Network",
                IpAddr::V4(Ipv4Addr::new(192, 168, 56, 1)),
            ),
            ("ZeroTier One", IpAddr::V4(Ipv4Addr::new(10, 147, 20, 5))),
        ];
        assert_eq!(pick_best_lan_ipv4(&only_virtual), None);
    }

    #[test]
    fn test_render_qr_svg_produces_valid_svg() {
        let svg = render_qr_svg(
            "https://192.168.1.42:54321/cam?token=0123456789ABCDEF0123456789ABCDEF",
        )
        .expect("render QR SVG");
        assert!(
            svg.trim_start().starts_with("<svg"),
            "SVG should start with <svg"
        );
        assert!(
            svg.trim_end().ends_with("</svg>"),
            "SVG should end with </svg>"
        );
        assert!(
            svg.contains("<path") || svg.contains("<rect"),
            "SVG should contain QR geometry"
        );
    }

    #[test]
    fn test_generate_session_token_is_128_bit_uppercase_hex_and_unique() {
        let t1 = generate_session_token();
        let t2 = generate_session_token();
        assert_eq!(t1.len(), 32);
        assert_eq!(t2.len(), 32);
        assert!(t1.chars().all(|c| matches!(c, '0'..='9' | 'A'..='F')));
        assert_ne!(t1, t2);
    }

    #[test]
    fn test_phone_session_info_wire_format() {
        let info = PhoneSessionInfo {
            mode: PhoneBridgeMode::WifiQr,
            url: "https://192.168.1.42:5555/cam?token=ABC".to_string(),
            qr_svg: "<svg></svg>".to_string(),
            token: "ABC".to_string(),
            port: 5555,
            lan_ip: Some("192.168.1.42".to_string()),
            device_serial: None,
            phone_connected: false,
            native_stream: false,
            viewer_ws_url: Some("ws://127.0.0.1:5556/viewer-frames?token=XYZ".to_string()),
        };
        let json = serde_json::to_string(&info).expect("serialize PhoneSessionInfo");
        assert!(json.contains("\"mode\":\"wifi_qr\""));
        assert!(json.contains("\"qrSvg\":\"<svg></svg>\""));
        assert!(json.contains("\"lanIp\":\"192.168.1.42\""));
        assert!(json.contains("\"deviceSerial\":null"));
        assert!(json.contains("\"phoneConnected\":false"));
        assert!(json.contains("\"nativeStream\":false"));
        assert!(json.contains("\"viewerWsUrl\":\"ws://127.0.0.1:5556/viewer-frames?token=XYZ\""));
    }
}
