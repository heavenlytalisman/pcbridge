use anyhow::Result;
use mdns_sd::{ServiceDaemon, ServiceInfo};
use std::net::UdpSocket;

pub fn detect_local_ipv4() -> String {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|sock| {
            sock.connect("8.8.8.8:80")?;
            Ok(sock.local_addr()?.ip().to_string())
        })
        .unwrap_or_else(|_| "127.0.0.1".to_string())
}

pub fn register_service(port: u16, instance_name: &str) -> Result<ServiceDaemon> {
    let mdns = ServiceDaemon::new()?;
    let service_type = "_pcbridge._tcp.local.";
    let host_name = format!("{instance_name}.local.");
    let ip = detect_local_ipv4();
    let info = ServiceInfo::new(service_type, instance_name, &host_name, &ip, port, None)?
        .enable_addr_auto();
    mdns.register(info)?;
    Ok(mdns)
}
