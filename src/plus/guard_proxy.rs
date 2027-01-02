//! Local proxy between the headless browser and the internet.
//!
//! The browser resolves names, follows redirects and loads scripts on its own, so checking the
//! first URL is not enough to keep it off the local network. All of its traffic goes through this
//! proxy instead, which connects only to addresses that `net_guard` accepts.

use crate::scraper::net_guard;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

const MAX_HEAD_BYTES: usize = 64 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(10);

/// A running proxy; dropping it closes the listener and every open connection.
pub struct GuardProxy {
    pub addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for GuardProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl GuardProxy {
    pub async fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let task = tokio::spawn(async move {
            // The set lives inside the task, so aborting it also ends the connections.
            let mut open = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        if let Ok((client, _)) = accepted {
                            open.spawn(async move {
                                let _ = serve(client).await;
                            });
                        }
                    }
                    Some(_) = open.join_next() => {}
                }
            }
        });
        Ok(Self { addr, task })
    }
}

async fn read_head(client: &mut TcpStream) -> std::io::Result<(String, Vec<u8>)> {
    let mut buf = Vec::with_capacity(2048);
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf.split_off(end + 4);
            buf.truncate(end);
            return Ok((String::from_utf8_lossy(&buf).into_owned(), rest));
        }
        if buf.len() > MAX_HEAD_BYTES || client.read_buf(&mut buf).await? == 0 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
    }
}

async fn connect_public(target: &Url) -> std::io::Result<TcpStream> {
    net_guard::check_url(target).map_err(std::io::Error::other)?;
    let host = target.host_str().unwrap_or_default();
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port = target.port_or_known_default().unwrap_or(443);
    let addrs = net_guard::resolve_public(host, port).await?;
    TcpStream::connect(addrs.as_slice()).await
}

async fn serve(mut client: TcpStream) -> std::io::Result<()> {
    let (head, rest) = tokio::time::timeout(IO_TIMEOUT, read_head(&mut client)).await??;
    let mut lines = head.split("\r\n");
    let mut request = lines.next().unwrap_or_default().split(' ');
    let method = request.next().unwrap_or_default();
    let raw_target = request.next().unwrap_or_default();
    let is_tunnel = method == "CONNECT";
    let parsed = if is_tunnel {
        Url::parse(&format!("https://{raw_target}/"))
    } else {
        Url::parse(raw_target)
    };

    let upstream = match parsed {
        Ok(ref url) if is_tunnel || url.scheme() == "http" => {
            tokio::time::timeout(IO_TIMEOUT, connect_public(url))
                .await
                .unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into()))
        }
        _ => Err(std::io::ErrorKind::InvalidInput.into()),
    };
    let (Ok(url), Ok(mut upstream)) = (parsed, upstream) else {
        tracing::warn!("headless request refused or unreachable: {raw_target}");
        return client
            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
    };

    if is_tunnel {
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await?;
    } else {
        // One request per connection, so the next one is checked against its own host.
        let mut out = format!("{method} {}", url.path());
        if let Some(query) = url.query() {
            out.push('?');
            out.push_str(query);
        }
        out.push_str(" HTTP/1.1\r\n");
        for line in lines {
            let name = line.split(':').next().unwrap_or_default();
            if !["connection", "proxy-connection", "keep-alive"]
                .iter()
                .any(|hop| name.trim().eq_ignore_ascii_case(hop))
            {
                out.push_str(line);
                out.push_str("\r\n");
            }
        }
        out.push_str("Connection: close\r\n\r\n");
        upstream.write_all(out.as_bytes()).await?;
    }
    upstream.write_all(&rest).await?;
    tokio::io::copy_bidirectional(&mut client, &mut upstream).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A page server on loopback that counts its visitors.
    async fn page_server(allowed: bool) -> (SocketAddr, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        if allowed {
            net_guard::allow_test_server(addr);
        }
        let hits = Arc::new(AtomicUsize::new(0));
        let count = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                let first = head.lines().next().unwrap_or("").to_string();
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{first}",
                            first.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        (addr, hits)
    }

    async fn ask(proxy: &GuardProxy, request: String) -> String {
        let mut sock = TcpStream::connect(proxy.addr).await.unwrap();
        sock.write_all(request.as_bytes()).await.unwrap();
        let mut out = Vec::new();
        let _ = sock.read_to_end(&mut out).await;
        String::from_utf8_lossy(&out).into_owned()
    }

    #[tokio::test]
    async fn forwards_allowed_hosts_and_refuses_local_ones() {
        let (open, open_hits) = page_server(true).await;
        let (private, private_hits) = page_server(false).await;
        let proxy = GuardProxy::start().await.unwrap();

        let ok = ask(
            &proxy,
            format!("GET http://{open}/j?uji=1&tanda=2 HTTP/1.1\r\nHost: {open}\r\n\r\n"),
        )
        .await;
        assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
        assert!(ok.ends_with("GET /j?uji=1&tanda=2 HTTP/1.1"), "{ok}");

        for request in [
            format!("GET http://{private}/ HTTP/1.1\r\nHost: {private}\r\n\r\n"),
            format!("CONNECT {private} HTTP/1.1\r\nHost: {private}\r\n\r\n"),
            format!("CONNECT localhost:{} HTTP/1.1\r\n\r\n", private.port()),
            "GET http://169.254.169.254/latest/meta-data/ HTTP/1.1\r\n\r\n".to_string(),
            "CONNECT 192.168.1.1:443 HTTP/1.1\r\n\r\n".to_string(),
            "GET file:///etc/passwd HTTP/1.1\r\n\r\n".to_string(),
        ] {
            let refused = ask(&proxy, request.clone()).await;
            assert!(refused.starts_with("HTTP/1.1 403"), "{request}: {refused}");
        }
        assert_eq!(open_hits.load(Ordering::SeqCst), 1);
        assert_eq!(private_hits.load(Ordering::SeqCst), 0);
    }
}
