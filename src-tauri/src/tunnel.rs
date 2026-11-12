use anyhow::{bail, Context, Result};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    sync::oneshot,
};
use uuid::Uuid;

pub struct Tunnel {
    child: Child,
    drain: tokio::task::JoinHandle<()>,
    config: PathBuf,
    pub url: String,
}

pub fn quick_tunnel_url(line: &str) -> Option<String> {
    for word in line.split_whitespace() {
        let word = word.trim_matches(|c: char| c == '|' || c == '"');
        let Some(host) = word.strip_prefix("https://") else {
            continue;
        };
        let Some(label) = host.strip_suffix(".trycloudflare.com") else {
            continue;
        };
        if !label.is_empty()
            && label.len() <= 63
            && label
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        {
            return Some(format!("https://{host}"));
        }
    }
    None
}

impl Tunnel {
    pub async fn start(port: u16) -> Result<Self> {
        let suffix = if cfg!(windows) { ".exe" } else { "" };
        let installed = std::env::current_exe()?
            .parent()
            .context("No executable directory")?
            .join(format!("cloudflared{suffix}"));
        let development = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join(format!("cloudflared-{}{suffix}", env!("UFS_TARGET")));
        let binary = if installed.is_file() {
            installed
        } else {
            development
        };
        if !binary.is_file() {
            bail!("The bundled tunnel binary is missing. Run npm run prepare:tunnel, then rebuild UFS.");
        }
        // Isolate quick tunnels from any existing user cloudflared configuration.
        let config = std::env::temp_dir().join(format!("ufs-tunnel-{}.yml", Uuid::new_v4()));
        tokio::fs::write(&config, "no-autoupdate: true\n").await?;
        let mut command = Command::new(binary);
        command
            .args(["tunnel", "--no-autoupdate", "--config"])
            .arg(&config)
            .args([
                "--url",
                &format!("http://127.0.0.1:{port}"),
                "--protocol",
                "http2",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                let _ = tokio::fs::remove_file(&config).await;
                return Err(error).context("Cannot start bundled cloudflared");
            }
        };
        let stderr = child.stderr.take().context("Cannot read tunnel status")?;
        let (sender, receiver) = oneshot::channel();
        let drain = tokio::spawn(async move {
            let mut sender = Some(sender);
            let mut public_url = None;
            let mut registered = false;
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(url) = quick_tunnel_url(&line) {
                    public_url = Some(url);
                }
                if line.contains("Registered tunnel connection") {
                    registered = true;
                }
                if let Some(url) = public_url.as_ref().filter(|_| registered) {
                    if let Some(sender) = sender.take() {
                        let _ = sender.send(url.clone());
                    }
                }
                // Keep draining stderr, but never echo public credentials or receiver data.
                if line.contains("ERR") {
                    tracing::debug!("cloudflared reported a connection error");
                }
            }
        });
        match tokio::time::timeout(Duration::from_secs(40), receiver).await {
            Ok(Ok(url)) => Ok(Self {
                child,
                drain,
                config,
                url,
            }),
            _ => {
                let _ = child.kill().await;
                drain.abort();
                let _ = tokio::fs::remove_file(config).await;
                bail!("Cloudflare could not create a tunnel. Check your internet connection and try again.");
            }
        }
    }
    pub fn exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
    pub async fn stop(&mut self) {
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
        self.drain.abort();
        let _ = tokio::fs::remove_file(&self.config).await;
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.drain.abort();
        let _ = std::fs::remove_file(&self.config);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_accept_official_quick_tunnel_hosts() {
        assert_eq!(
            quick_tunnel_url("INF | https://calm-lake-123.trycloudflare.com |"),
            Some("https://calm-lake-123.trycloudflare.com".into())
        );
        for bad in [
            "https://foo.trycloudflare.com.evil.test",
            "http://foo.trycloudflare.com",
            "https://a@b.trycloudflare.com",
            "https://a.trycloudflare.com/path",
        ] {
            assert!(quick_tunnel_url(bad).is_none());
        }
    }
}
