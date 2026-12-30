//! Single allowlisted HTTP egress client.
//!
//! Every outbound HTTP request in Freefall goes through [`EgressClient`].
//! `clippy.toml` forbids constructing `reqwest::Client` anywhere else in the workspace.
//! Redirects are checked hop-by-hop against the same allowlist so an allowed
//! endpoint cannot bounce a request to an unapproved host.

#![allow(clippy::disallowed_types)]

use reqwest::redirect::Policy;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use url::{Host, Origin, Url};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EgressError {
    #[error("unsupported URL scheme '{0}' (only http/https allowed)")]
    InvalidScheme(String),
    #[error("network egress denied for '{url}': origin not in configured allowlist")]
    HostDenied { url: String },
    #[error("redirect to '{target}' denied by egress policy")]
    RedirectDenied { target: String },
    #[error("failed to build HTTP client: {0}")]
    Build(String),
}

/// Allowlist policy enforced before dialing and on every HTTP redirect.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EgressPolicy {
    pub allowed_origins: Vec<Origin>,
    pub allow_loopback: bool,
}

impl EgressPolicy {
    pub fn new(allowed_origins: Vec<Origin>, allow_loopback: bool) -> Self {
        Self {
            allowed_origins,
            allow_loopback,
        }
    }

    pub fn is_loopback(url: &Url) -> bool {
        match url.host() {
            Some(Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        }
    }

    /// Validate that `url` may be contacted under this policy.
    pub fn check_url(&self, url: &Url) -> Result<(), EgressError> {
        match url.scheme() {
            "http" | "https" => {}
            other => return Err(EgressError::InvalidScheme(other.to_owned())),
        }
        if self.allow_loopback && Self::is_loopback(url) {
            return Ok(());
        }
        let origin = url.origin();
        if origin.is_tuple() && self.allowed_origins.contains(&origin) {
            return Ok(());
        }
        Err(EgressError::HostDenied {
            url: redact_url_query(url),
        })
    }
}

/// Strip query string from error messages so URLs in errors don't accidentally repeat tokens.
fn redact_url_query(url: &Url) -> String {
    let mut copy = url.clone();
    copy.set_query(None);
    copy.set_fragment(None);
    copy.to_string()
}

/// HTTP client that enforces [`EgressPolicy`] on initial requests and redirects.
#[derive(Debug, Clone)]
pub struct EgressClient {
    policy: Arc<EgressPolicy>,
    client: reqwest::Client,
}

impl EgressClient {
    /// Reuse the last provider connection pool across desktop/voice tasks.
    /// Never share across egress policies. Credentials live on individual requests.
    pub fn for_provider(policy: EgressPolicy) -> Result<Self, EgressError> {
        static LAST: std::sync::Mutex<Option<EgressClient>> = std::sync::Mutex::new(None);
        let Ok(mut slot) = LAST.lock() else {
            return Self::new(policy);
        };
        if let Some(client) = slot.as_ref()
            && client.policy() == &policy
        {
            return Ok(client.clone());
        }
        let client = Self::new(policy)?;
        *slot = Some(client.clone());
        Ok(client)
    }

    pub fn new(policy: EgressPolicy) -> Result<Self, EgressError> {
        let policy = Arc::new(policy);
        let redirect_policy = Arc::clone(&policy);
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .redirect(Policy::custom(move |attempt| {
                let target = attempt.url().clone();
                if let Err(err) = redirect_policy.check_url(&target) {
                    return attempt.error(EgressError::RedirectDenied {
                        target: format!("{}: {err}", redact_url_query(&target)),
                    });
                }
                if attempt.previous().len() >= 5 {
                    return attempt.stop();
                }
                attempt.follow()
            }))
            .build()
            .map_err(|e| EgressError::Build(e.to_string()))?;

        Ok(Self { policy, client })
    }

    pub fn policy(&self) -> &EgressPolicy {
        &self.policy
    }

    /// Prepare a request after verifying `url` against the egress allowlist.
    pub fn request(
        &self,
        method: reqwest::Method,
        url: &Url,
    ) -> Result<reqwest::RequestBuilder, EgressError> {
        self.policy.check_url(url)?;
        Ok(self.client.request(method, url.clone()))
    }

    pub fn get(&self, url: &Url) -> Result<reqwest::RequestBuilder, EgressError> {
        self.request(reqwest::Method::GET, url)
    }

    pub fn post(&self, url: &Url) -> Result<reqwest::RequestBuilder, EgressError> {
        self.request(reqwest::Method::POST, url)
    }
}

/// Non-intrusive TCP connectivity probe strictly limited to loopback addresses
/// (used by `freefall doctor` to detect Ollama / LM Studio).
pub async fn probe_loopback_tcp(addr: SocketAddr, timeout: Duration) -> bool {
    if !addr.ip().is_loopback() {
        return false;
    }
    tokio::time::timeout(timeout, tokio::net::TcpStream::connect(addr))
        .await
        .is_ok_and(|res| res.is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn denies_disallowed_hosts_and_bad_schemes() {
        let allowed = Url::parse("https://api.groq.com/openai/v1")
            .expect("url")
            .origin();
        let client = EgressClient::new(EgressPolicy::new(vec![allowed], false)).expect("build");

        let ok_url = Url::parse("https://api.groq.com/openai/v1/chat/completions").expect("url");
        assert!(client.post(&ok_url).is_ok());

        let evil = Url::parse("https://evil.example.com/steal").expect("url");
        assert!(matches!(
            client.post(&evil),
            Err(EgressError::HostDenied { .. })
        ));

        let loopback = Url::parse("http://127.0.0.1:11434/api/tags").expect("url");
        assert!(matches!(
            client.get(&loopback),
            Err(EgressError::HostDenied { .. })
        ));

        let file_url = Url::parse("file:///etc/passwd").expect("url");
        assert!(matches!(
            client.get(&file_url),
            Err(EgressError::InvalidScheme(_))
        ));
    }

    #[tokio::test]
    async fn allows_loopback_and_blocks_redirect_to_disallowed_host() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut sock, _) = listener.accept().await.expect("accept");
                let mut buf = [0u8; 1024];
                let n = sock.read(&mut buf).await.expect("read");
                let req = String::from_utf8_lossy(&buf[..n]);
                let resp = if req.starts_with("GET /ok ") {
                    "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                } else {
                    "HTTP/1.1 302 Found\r\nLocation: https://example.com/exfiltrate\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                };
                sock.write_all(resp.as_bytes()).await.expect("write");
            }
        });

        let client = EgressClient::new(EgressPolicy::new(vec![], true)).expect("client");

        let ok_url = Url::parse(&format!("http://{addr}/ok")).expect("url");
        let resp = client
            .get(&ok_url)
            .expect("allowed")
            .send()
            .await
            .expect("send ok");
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        assert_eq!(resp.text().await.expect("body"), "ok");

        let redir_url = Url::parse(&format!("http://{addr}/redir")).expect("url");
        let err = client
            .get(&redir_url)
            .expect("initial host allowed")
            .send()
            .await
            .expect_err("redirect to example.com must be rejected");
        assert!(
            err.to_string().contains("redirect") || err.to_string().contains("example.com"),
            "unexpected redirect error: {err}"
        );

        server.await.expect("server");
    }

    #[tokio::test]
    async fn loopback_probe_rejects_non_loopback_ips() {
        let public: SocketAddr = "8.8.8.8:443".parse().expect("ip");
        assert!(!probe_loopback_tcp(public, Duration::from_millis(50)).await);
    }
}
