//! Writes the settings of every tool for the server on this Mac into a home folder, as `guardian setup --apply` does, and
//! shows what changed: `render <home> <port> <tls|plain> <folder of the service>`. For trying them in a throwaway folder.
use guardian_setup::{State, check, connect, service::Served};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let home = PathBuf::from(args.next().ok_or("home folder")?);
    let port = args.next().ok_or("port")?.parse()?;
    let tls = args.next().ok_or("tls or plain")? == "tls";
    let folder = PathBuf::from(args.next().ok_or("folder of the service")?);
    let served = Some(Served { tls, port });
    std::fs::create_dir_all(&home)?;
    connect(&home, "/bin/sh", &folder, served, None)?;
    for tool in check(&home, "/bin/sh", &folder, served)? {
        let state = match tool.state {
            State::Ready => "ready".to_owned(),
            State::Change { .. } => "would change".to_owned(),
            State::Conflict(why) => format!("not changed: {why}"),
        };
        println!("{}: {state} ({})", tool.name, tool.file.display());
    }
    Ok(())
}
