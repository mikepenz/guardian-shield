//! Runs the proxy alone: `proxy <data folder> <address> [<registry>=<mirror> ...]`
use guardian_core::Store;
use guardian_proxy::{Authority, Engine, Mirror, Upstream, server};
use std::{path::PathBuf, sync::Arc};

#[global_allocator]
static ALLOCATOR: guardian_proxy::allocator::Allocator = guardian_proxy::allocator::Allocator;

#[tokio::main(worker_threads = 4)]
async fn main() -> Result<(), guardian_proxy::Error> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().ok_or("data folder")?);
    std::fs::create_dir_all(&dir)?;
    let store = Arc::new(Store::open(&dir.join("guardian.db"))?);
    let authority = Authority::open(&dir, "Guardian Shield", &server::hosts())?;
    let engine = Engine::new(store.clone(), Upstream::new()?);
    let server = server::Server::new(engine.clone(), &authority);
    let listener = tokio::net::TcpListener::bind(args.next().ok_or("address")?).await?;
    for m in args {
        let (registry, url) = m.split_once('=').ok_or("registry=mirror")?;
        engine.set_mirror(registry, Some(Mirror::new(url, None)?))?;
    }
    println!("ready {}", listener.local_addr()?);
    tokio::select! {
        r = server.proxy(listener) => r?,
        _ = tokio::signal::ctrl_c() => {}
    }
    store.flush();
    Ok(())
}
