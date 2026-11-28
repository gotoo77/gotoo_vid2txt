//! Per-job YouTube HTTPS CONNECT gate. No generic HTTP forwarding or TLS interception.
use super::contract::{McpFailure, Result};
use std::{
    net::{IpAddr, SocketAddr},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
    time::{timeout, Duration},
};
use tokio_util::sync::CancellationToken;

const MAX_NETWORK_BYTES: u64 = 256 * 1024 * 1024;

pub struct Relay {
    pub address: String,
    pub exceeded: Arc<AtomicBool>,
    task: Option<JoinHandle<()>>,
    stop: CancellationToken,
}
impl Relay {
    pub async fn start() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|_| McpFailure("network_unavailable"))?;
        let address = format!(
            "http://{}",
            listener
                .local_addr()
                .map_err(|_| McpFailure("network_unavailable"))?
        );
        let budget = Arc::new(AtomicU64::new(0));
        let exceeded = Arc::new(AtomicBool::new(false));
        let limit_flag = exceeded.clone();
        let stop = CancellationToken::new();
        let stopped = stop.clone();
        let task = tokio::spawn(async move {
            let mut tunnels = JoinSet::new();
            loop {
                tokio::select! {
                    biased;
                    _ = stopped.cancelled() => break,
                    accepted = listener.accept() => {
                        let Ok((stream,_)) = accepted else { break; };
                        if tunnels.len() >= 8 { drop(stream); continue; }
                        let budget = budget.clone();
                        let flag = limit_flag.clone();
                        tunnels.spawn(async move { let _ = tunnel(stream,budget,flag).await; });
                    }
                    _ = tunnels.join_next(), if !tunnels.is_empty() => {}
                }
            }
            tunnels.shutdown().await;
        });
        Ok(Self {
            address,
            exceeded,
            task: Some(task),
            stop,
        })
    }
    pub async fn close(mut self) {
        self.stop.cancel();
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}
impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.cancel();
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

fn allowed_host(host: &str) -> bool {
    if host.len() > 253
        || !host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
    {
        return false;
    }
    host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host.ends_with(".googlevideo.com")
        || host == "youtubei.googleapis.com"
        || host.ends_with(".ytimg.com")
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !(matches!(a, 0 | 10 | 127 | 224..=255)
                || (a == 100 && (64..=127).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..=31).contains(&b))
                || (a == 192 && (b == 168 || b == 0 || (b == 88 && c == 99) || (b == 2)))
                || (a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100)))
                || (a == 203 && b == 0 && c == 113))
        }
        IpAddr::V6(v) => {
            let s = v.segments();
            // Conservative public-unicast subset; reject mapped, transition,
            // documentation, local, multicast and special-purpose prefixes.
            (s[0] & 0xe000) == 0x2000
                && !matches!(s[0], 0x2002 | 0x3ffe | 0x3fff)
                && !(s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8))
        }
    }
}

fn checked_addresses(addresses: Vec<SocketAddr>) -> std::io::Result<Vec<SocketAddr>> {
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|a| !public_ip(a.ip()) || a.port() != 443)
    {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    Ok(addresses)
}

async fn tunnel(
    mut client: TcpStream,
    budget: Arc<AtomicU64>,
    flag: Arc<AtomicBool>,
) -> std::io::Result<()> {
    let upstream: std::result::Result<std::io::Result<TcpStream>, _> =
        timeout(Duration::from_secs(10), async {
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                if header.len() >= 4096 {
                    return Err(std::io::ErrorKind::PermissionDenied.into());
                }
                header.push(client.read_u8().await?);
            }
            let text =
                std::str::from_utf8(&header).map_err(|_| std::io::ErrorKind::PermissionDenied)?;
            let first = text
                .lines()
                .next()
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<_>>();
            if first.len() != 3
                || first[0] != "CONNECT"
                || !matches!(first[2], "HTTP/1.1" | "HTTP/1.0")
            {
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
            let host = first[1]
                .strip_suffix(":443")
                .filter(|h| allowed_host(h))
                .ok_or(std::io::ErrorKind::PermissionDenied)?;
            let addresses =
                checked_addresses(tokio::net::lookup_host((host, 443)).await?.collect())?;
            // Connect to a checked IP, never resolve the hostname a second time.
            for addr in addresses {
                if let Ok(upstream) = TcpStream::connect(addr).await {
                    return Ok(upstream);
                }
            }
            Err(std::io::ErrorKind::ConnectionRefused.into())
        })
        .await;
    let upstream = match upstream {
        Ok(Ok(s)) => s,
        _ => {
            client
                .write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n")
                .await?;
            return Ok(());
        }
    };
    client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .await?;
    relay_data(client, upstream, budget, flag).await
}

async fn relay_data(
    client: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    upstream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    budget: Arc<AtomicU64>,
    flag: Arc<AtomicBool>,
) -> std::io::Result<()> {
    let (mut cr, mut cw) = tokio::io::split(client);
    let (mut ur, mut uw) = tokio::io::split(upstream);
    let (activity, mut updates) = tokio::sync::watch::channel(tokio::time::Instant::now());
    tokio::select! {
        result = async {
            tokio::try_join!(copy_budget(&mut cr,&mut uw,&budget,&flag,Some(&activity)),copy_budget(&mut ur,&mut cw,&budget,&flag,Some(&activity)))?;
            Ok(())
        } => result,
        _ = async {
            loop {
                let deadline = *updates.borrow_and_update()+Duration::from_secs(30);
                tokio::select! {
                    biased;
                    changed = updates.changed() => { if changed.is_err() { break; } }
                    _ = tokio::time::sleep_until(deadline) => break,
                }
            }
        } => Err(std::io::ErrorKind::TimedOut.into()),
    }
}

async fn copy_budget(
    reader: &mut (impl tokio::io::AsyncRead + Unpin),
    writer: &mut (impl tokio::io::AsyncWrite + Unpin),
    budget: &AtomicU64,
    flag: &AtomicBool,
    activity: Option<&tokio::sync::watch::Sender<tokio::time::Instant>>,
) -> std::io::Result<()> {
    let mut bytes = [0u8; 16384];
    loop {
        let n = reader.read(&mut bytes).await?;
        if n == 0 {
            writer.shutdown().await?;
            return Ok(());
        }
        if let Some(activity) = activity {
            activity.send_replace(tokio::time::Instant::now());
        }
        let mut used = budget.load(Ordering::SeqCst);
        let charged = loop {
            let Some(next) = used
                .checked_add(n as u64)
                .filter(|v| *v <= MAX_NETWORK_BYTES)
            else {
                break false;
            };
            match budget.compare_exchange_weak(used, next, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => break true,
                Err(actual) => used = actual,
            }
        };
        if !charged {
            flag.store(true, Ordering::SeqCst);
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        writer.write_all(&bytes[..n]).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(start_paused = true)]
    async fn quiet_reverse_direction_does_not_interrupt_an_active_download() {
        let (mut app, client) = tokio::io::duplex(128);
        let (upstream, mut source) = tokio::io::duplex(128);
        let pump = tokio::spawn(relay_data(
            client,
            upstream,
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicBool::new(false)),
        ));
        for _ in 0..5 {
            source.write_all(b"x").await.unwrap();
            let mut byte = [0];
            app.read_exact(&mut byte)
                .await
                .expect("ongoing traffic keeps both tunnel directions alive");
            tokio::time::advance(Duration::from_secs(10)).await;
        }
        drop(app);
        drop(source);
        pump.await.unwrap().unwrap();
    }
    #[tokio::test]
    async fn shutdown_closes_incomplete_tunnels_before_returning() {
        let relay = Relay::start().await.unwrap();
        let address = relay.address.strip_prefix("http://").unwrap();
        let mut c = TcpStream::connect(address).await.unwrap();
        c.write_all(b"CONNECT ").await.unwrap();
        relay.close().await;
        let mut bytes = [0; 1];
        let result = timeout(Duration::from_secs(1), c.read(&mut bytes))
            .await
            .unwrap();
        assert!(matches!(result, Ok(0) | Err(_)));
    }
    #[test]
    fn rejects_rebinding_special_ips_and_domain_confusion() {
        for host in [
            "localhost",
            "youtube.com.evil.test",
            "youtube.com@localhost",
            "googlevideo.com.evil",
            "127.0.0.1",
            "www.youtube.com.",
        ] {
            assert!(!allowed_host(host), "{host}");
        }
        for ip in [
            "0.0.0.0",
            "127.0.0.1",
            "10.1.2.3",
            "100.64.1.2",
            "169.254.169.254",
            "172.16.0.1",
            "192.168.1.1",
            "192.0.2.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "fc00::1",
            "fe80::1",
            "2001:db8::1",
            "2002:7f00:1::",
        ] {
            assert!(!public_ip(ip.parse().unwrap()), "{ip}");
        }
        assert!(public_ip("142.250.1.1".parse().unwrap()));
        assert!(public_ip("2001:4860:4826:400::".parse().unwrap()));
        assert!(!public_ip("2001:20::1".parse().unwrap()));
        assert!(checked_addresses(vec![
            "142.250.1.1:443".parse().unwrap(),
            "127.0.0.1:443".parse().unwrap()
        ])
        .is_err());
    }
    #[tokio::test]
    async fn actual_connect_denial_does_not_contact_local_listener() {
        let target = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let relay = Relay::start().await.unwrap();
        let address = relay.address.strip_prefix("http://").unwrap();
        for destination in [
            target.local_addr().unwrap().to_string(),
            "127.0.0.1:443".into(),
            "youtube.com.evil.test:443".into(),
        ] {
            let mut c = TcpStream::connect(address).await.unwrap();
            c.write_all(format!("CONNECT {destination} HTTP/1.1\r\n\r\n").as_bytes())
                .await
                .unwrap();
            let mut response = Vec::new();
            c.read_to_end(&mut response).await.unwrap();
            assert!(response.starts_with(b"HTTP/1.1 403"));
        }
        assert!(timeout(Duration::from_millis(30), target.accept())
            .await
            .is_err());
    }
    #[tokio::test]
    async fn budget_is_shared_between_both_tunnel_directions() {
        let budget = AtomicU64::new(MAX_NETWORK_BYTES - 2);
        let flag = AtomicBool::new(false);
        let mut sink = tokio::io::sink();
        copy_budget(&mut &b"ab"[..], &mut sink, &budget, &flag, None)
            .await
            .unwrap();
        assert!(copy_budget(&mut &b"x"[..], &mut sink, &budget, &flag, None)
            .await
            .is_err());
        assert!(flag.load(Ordering::SeqCst));
    }
}
