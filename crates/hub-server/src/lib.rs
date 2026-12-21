//! 9AIHub HTTP server: OpenAI/Anthropic-compatible proxy + admin API.
#![forbid(unsafe_code)]

use std::net::SocketAddr;

pub struct ServerOptions {
    pub paths: hub_store::Paths,
    pub host: Option<String>,
    pub port: Option<u16>,
}

pub struct ServerHandle {
    pub addr: SocketAddr,
    pub api_key: String,
}

pub async fn start(opts: ServerOptions) -> anyhow::Result<ServerHandle> {
    let _ = opts;
    todo!("hub-server: start")
}
