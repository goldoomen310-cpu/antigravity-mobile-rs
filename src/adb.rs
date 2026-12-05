use mdns_sd::{ServiceDaemon, ServiceEvent};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct AdbService {
    pub instance: String,
    pub service_type: String,
    pub host: String,
    pub port: u16,
}

pub fn discover_wireless_adb(timeout_ms: u64) -> Result<Vec<AdbService>, String> {
    let mdns = ServiceDaemon::new().map_err(|e| format!("mDNS init failed: {e}"))?;
    let mut found = Vec::new();

    for svc_type in ["_adb-tls-connect._tcp.local.", "_adb-tls-pairing._tcp.local."] {
        let rx = mdns
            .browse(svc_type)
            .map_err(|e| format!("mDNS browse failed: {e}"))?;
        let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms / 2);
        while std::time::Instant::now() < deadline {
            if let Ok(ServiceEvent::ServiceResolved(info)) =
                rx.recv_timeout(Duration::from_millis(120))
            {
                let host = info
                    .get_addresses()
                    .iter()
                    .next()
                    .map(|ip| ip.to_string())
                    .unwrap_or_else(|| info.get_hostname().to_string());
                found.push(AdbService {
                    instance: info.get_fullname().to_string(),
                    service_type: svc_type.to_string(),
                    host,
                    port: info.get_port(),
                });
            }
        }
        let _ = mdns.stop_browse(svc_type);
    }

    let _ = mdns.shutdown();
    Ok(found)
}
