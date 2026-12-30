use std::net::Ipv4Addr;
use ufs::{server, state::Manager};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let manager = Manager::new(None);
    let mut paths = Vec::new();
    let mut library = Vec::new();
    let mut bind = Ipv4Addr::LOCALHOST;
    let mut args = std::env::args().skip(1);
    let mut settings = manager.state.read().await.settings.clone();
    settings.pin = std::env::var("UFS_PIN").unwrap_or_default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => {
                bind = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--bind requires an IPv4 address"))?
                    .parse()?
            }
            "--port" => {
                settings.port = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--port requires a number"))?
                    .parse()?
            }
            "--library" => library.push(
                args.next()
                    .ok_or_else(|| anyhow::anyhow!("--library requires a folder"))?,
            ),
            "--global" => settings.mode = ufs::state::NetworkMode::Global,
            "--help" => {
                println!("ufs-server [--bind 127.0.0.1] [--port 8080] [--global] [--library folder]… [absolute paths…]\nSet UFS_PIN to a 4–6 digit PIN or an 8–128 character password. No files are shared by default.");
                return Ok(());
            }
            _ if arg.starts_with("--") => anyhow::bail!("Unknown option {arg}"),
            _ => paths.push(arg),
        }
    }
    manager.update_settings(settings).await?;
    if !paths.is_empty() {
        manager.add_paths(paths).await?;
    }
    if !library.is_empty() {
        manager.add_library_folders(library).await?;
    }
    server::start_on(manager.clone(), Some(bind)).await?;
    let snapshot = manager.snapshot().await;
    println!(
        "UFS listening at {}",
        snapshot.server.url.unwrap_or_default()
    );
    if std::env::var("UFS_PIN").is_err() {
        println!("Session PIN: {}", snapshot.server.pin);
    }
    tokio::signal::ctrl_c().await?;
    server::stop(manager).await
}
