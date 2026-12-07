//! The real [`Http`] over `ureq`.

use std::time::Duration;

use crate::{Http, UpdateError};

/// A `http://` address on this machine with a port, the only plain-text
/// address ever accepted (for tests against a local server).
pub(crate) fn is_loopback_base(base: &str) -> bool {
    ["http://127.0.0.1:", "http://localhost:"]
        .iter()
        .filter_map(|prefix| base.strip_prefix(prefix))
        .any(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

/// A loopback `http://` URL, with or without a path.
fn is_loopback_url(url: &str) -> bool {
    ["http://127.0.0.1:", "http://localhost:"]
        .iter()
        .filter_map(|prefix| url.strip_prefix(prefix))
        .any(|rest| {
            let port = rest.split('/').next().unwrap_or("");
            !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())
        })
}

/// HTTPS requests with timeouts and a size limit.
pub struct UreqHttp;

impl Http for UreqHttp {
    fn get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, UpdateError> {
        if !url.starts_with("https://") && !is_loopback_url(url) {
            return Err(UpdateError::UntrustedUrl(url.to_string()));
        }
        let network = |err: ureq::Error| UpdateError::Network(err.to_string());
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(120)))
            .user_agent(concat!("myterm-update/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        let mut response = agent.get(url).call().map_err(network)?;
        response
            .body_mut()
            .with_config()
            .limit(max_bytes as u64)
            .read_to_vec()
            .map_err(network)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    /// Serve one canned HTTP response on a free loopback port.
    fn serve(status: &str, body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let status = status.to_string();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        format!("http://127.0.0.1:{port}/x")
    }

    #[test]
    fn a_body_is_returned() {
        let url = serve("200 OK", b"hello".to_vec());
        assert_eq!(UreqHttp.get(&url, 1024).unwrap(), b"hello");
    }

    #[test]
    fn a_body_over_the_limit_is_an_error_not_a_truncated_success() {
        let url = serve("200 OK", vec![b'a'; 5000]);
        assert!(UreqHttp.get(&url, 100).is_err());
    }

    #[test]
    fn an_http_error_status_is_an_error() {
        let url = serve("404 Not Found", b"nope".to_vec());
        assert!(matches!(
            UreqHttp.get(&url, 1024),
            Err(UpdateError::Network(_))
        ));
    }

    #[test]
    fn nothing_listening_is_a_network_error() {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert!(matches!(
            UreqHttp.get(&format!("http://127.0.0.1:{port}/x"), 10),
            Err(UpdateError::Network(_))
        ));
    }

    #[test]
    fn plain_http_to_another_machine_is_refused_before_connecting() {
        for url in [
            "http://example.com/x",
            "http://127.0.0.1.evil.com/x",
            "ftp://127.0.0.1/x",
            "file:///etc/passwd",
        ] {
            let err = UreqHttp.get(url, 10).unwrap_err();
            assert!(
                matches!(err, UpdateError::UntrustedUrl(_)),
                "{url}: {err:?}"
            );
        }
    }
}
