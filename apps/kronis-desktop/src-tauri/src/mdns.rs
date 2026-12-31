use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Notify;

#[cfg_attr(target_os = "android", allow(dead_code))]
pub const KRONIS_MDNS_SERVICE_TYPE: &str = "_kronis._tcp.local.";

/// Extracts the normalized lowercase peer public key and optional device name from mDNS TXT pairs.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(crate) fn extract_txt_value<'a>(
    entries: impl IntoIterator<Item = (&'a str, &'a str)>,
    key: &str,
) -> Option<String> {
    for (k, v) in entries {
        if k.eq_ignore_ascii_case(key) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Extracts the normalized lowercase peer public key from mDNS TXT key/value pairs.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(crate) fn extract_pubkey_from_txt<'a>(
    entries: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<String> {
    extract_txt_value(entries, "pk").map(|v| v.to_ascii_lowercase())
}

#[cfg(not(target_os = "android"))]
pub fn spawn_mdns_service(
    data_dir: PathBuf,
    self_pubkey_hex: String,
    device_id: String,
    device_name: String,
    sync_port: u16,
    wake_notify: Arc<Notify>,
) {
    let own_pk = self_pubkey_hex.trim().to_ascii_lowercase();
    tokio::task::spawn_blocking(move || {
        let Ok(daemon) = mdns_sd::ServiceDaemon::new() else {
            return;
        };

        let short_pk = if own_pk.len() >= 12 {
            &own_pk[..12]
        } else {
            &own_pk
        };
        let instance_name = format!("kronis-{short_pk}");
        let host_name = format!("{instance_name}.local.");
        let properties = [
            ("pk", own_pk.as_str()),
            ("id", device_id.as_str()),
            ("name", device_name.as_str()),
        ];

        if let Ok(mut service_info) = mdns_sd::ServiceInfo::new(
            KRONIS_MDNS_SERVICE_TYPE,
            &instance_name,
            &host_name,
            "",
            sync_port,
            &properties[..],
        ) {
            service_info = service_info.enable_addr_auto();
            let _ = daemon.register(service_info);
        }

        let Ok(receiver) = daemon.browse(KRONIS_MDNS_SERVICE_TYPE) else {
            return;
        };

        while let Ok(event) = receiver.recv() {
            if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
                let txt_pairs: Vec<(&str, &str)> = info
                    .get_properties()
                    .iter()
                    .map(|p| (p.key(), p.val_str()))
                    .collect();
                let Some(peer_pk) = extract_pubkey_from_txt(txt_pairs.iter().copied()) else {
                    continue;
                };
                if peer_pk == own_pk {
                    continue;
                }
                let peer_name = extract_txt_value(txt_pairs.iter().copied(), "name");
                let port = info.get_port();
                if port == 0 {
                    continue;
                }
                let addrs = info.get_addresses();
                let chosen_ip = addrs
                    .iter()
                    .copied()
                    .find(|ip| ip.is_ipv4() && !ip.is_loopback() && !ip.is_unspecified())
                    .or_else(|| {
                        addrs
                            .iter()
                            .copied()
                            .find(|ip| !ip.is_loopback() && !ip.is_unspecified())
                    });
                let Some(ip) = chosen_ip else {
                    continue;
                };
                let discovered = std::net::SocketAddr::new(ip, port);
                if crate::live::upsert_trusted_mesh_peer(
                    &data_dir,
                    &peer_pk,
                    discovered,
                    peer_name.as_deref(),
                ) {
                    wake_notify.notify_one();
                }
            }
        }
    });
}

#[cfg(target_os = "android")]
pub fn spawn_mdns_service(
    _data_dir: PathBuf,
    _self_pubkey_hex: String,
    _device_id: String,
    _device_name: String,
    _sync_port: u16,
    _wake_notify: Arc<Notify>,
) {
    // Android uses inbound address learning + optional NsdManager.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_normalized_pubkey_from_mdns_txt() {
        let entries = [("id", "dev-1"), ("PK", "  AbCdEf1234  "), ("name", "nixos")];
        assert_eq!(
            extract_pubkey_from_txt(entries),
            Some("abcdef1234".to_string())
        );
        assert_eq!(extract_pubkey_from_txt([("id", "dev-1")]), None);
    }
}
