//! The thread of mediasoup that carries the packets, and its port.

use anyhow::{Context as _, Result};
use mediasoup::prelude::*;

use crate::config::Config;

/// How much the system keeps for a port while the thread is busy, in bytes. A whole
/// picture of a shared screen comes at once.
const SOCKET_BUFFER: u32 = 4 * 1024 * 1024;

/// A thread and its port.
pub struct Engine {
    pub worker: Worker,
    pub server: WebRtcServer,
}

impl Engine {
    /// Starts it on the first port of `config`.
    pub async fn start(manager: &WorkerManager, config: &Config) -> Result<Self> {
        let mut settings = WorkerSettings::default();
        settings.log_level = WorkerLogLevel::Warn;
        let worker = manager.create_worker(settings).await?;
        worker
            .on_dead(|_| {
                // Mostly it takes the process with it anyway. The supervisor starts
                // another one.
                tracing::error!("the media thread died");
                std::process::exit(1);
            })
            .detach();

        let listen = |protocol| TransportListenInfo {
            protocol,
            ip: config.address,
            announced_address: None,
            expose_internal_ip: None,
            port: Some(config.port),
            port_range: None,
            flags: None,
            send_buffer_size: Some(SOCKET_BUFFER),
            recv_buffer_size: Some(SOCKET_BUFFER),
            tcp_validation_timeout_ms: None,
        };
        let infos = WebRtcServerListenInfos::new(listen(TransportProtocol::Udp))
            .insert(listen(TransportProtocol::Tcp));
        let server = worker
            .create_webrtc_server(WebRtcServerOptions::new(infos))
            .await
            .with_context(|| format!("cannot use port {}", config.port))?;
        Ok(Self { worker, server })
    }

    pub async fn open_router(&self) -> Result<Router> {
        Ok(self
            .worker
            .create_router(RouterOptions::new(crate::codecs::all()))
            .await?)
    }
}
