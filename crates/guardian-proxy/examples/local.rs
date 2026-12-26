//! Runs the server for tools on this Mac alone: `local <data folder> <port> [plain]`
//! With HTTPS it also writes `local/java-trust.jks`, as the service does for Java: the certificates in the file that `JAVA_LIST_FROM`
//! names (if set) and the root of the server.
use guardian_core::Store;
use guardian_proxy::{Engine, Upstream, engine::Unknown, local};
use std::{path::PathBuf, sync::Arc};

#[global_allocator]
static ALLOCATOR: guardian_proxy::allocator::Allocator = guardian_proxy::allocator::Allocator;

#[tokio::main(worker_threads = 4)]
async fn main() -> Result<(), guardian_proxy::Error> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().ok_or("data folder")?);
    let port: u16 = args.next().ok_or("port")?.parse()?;
    let plain = args.next().as_deref() == Some("plain");
    std::fs::create_dir_all(dir.join("local"))?;
    let store = Arc::new(Store::open(&dir.join("guardian.db"))?);
    let authority = if plain { None } else { Some(local::certificate(&dir.join("local"))?) };
    let server = local::Local::new(Engine::new(store.clone(), Upstream::new()?), authority.as_ref());
    let mut all = tokio::task::JoinSet::new();
    for address in local::ADDRESSES {
        let listener = tokio::net::TcpListener::bind((address, port)).await?;
        println!("ready {}", listener.local_addr()?);
        all.spawn(server.clone().serve(listener, |_, _| Arc::new(Unknown)));
    }
    if let Some(authority) = &authority {
        println!("certificate {}", dir.join("local/root.pem").display());
        use rustls::pki_types::{CertificateDer, pem::PemObject};
        let mut all = std::env::var_os("JAVA_LIST_FROM").map(std::fs::read).transpose()?.unwrap_or_default();
        all.extend(format!("\n{}", authority.root_pem).bytes());
        let certificates = CertificateDer::pem_slice_iter(&all).collect::<Result<Vec<_>, _>>()?;
        std::fs::write(dir.join("local/java-trust.jks"), guardian_proxy::java::trust_store(&certificates))?;
        println!("java list {}", dir.join("local/java-trust.jks").display());
    }
    tokio::select! {
        r = all.join_next() => r.ok_or("nothing to serve")???,
        _ = tokio::signal::ctrl_c() => {}
    }
    store.flush();
    Ok(())
}
