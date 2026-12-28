//! The threads that carry the calls. Each has a port of its own.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use mediasoup::prelude::*;

use crate::config::Config;

/// How much the system keeps for a port while the thread is busy, in bytes. A whole
/// picture of a shared screen comes at once.
const SOCKET_BUFFER: u32 = 4 * 1024 * 1024;

/// A thread and its port.
pub struct MediaWorker {
    worker: Worker,
    pub server: WebRtcServer,
}

impl MediaWorker {
    pub async fn start_all(manager: &WorkerManager, config: &Config) -> Result<Vec<Arc<Self>>> {
        let mut workers = Vec::new();
        for index in 0..config.workers {
            let port = config.port + index;
            let worker = Self::start(manager, config, port)
                .await
                .with_context(|| format!("cannot use port {port}"))?;
            workers.push(Arc::new(worker));
        }
        Ok(workers)
    }

    pub async fn start(manager: &WorkerManager, config: &Config, port: u16) -> Result<Self> {
        let mut settings = WorkerSettings::default();
        settings.log_level = WorkerLogLevel::Warn;
        let worker = manager.create_worker(settings).await?;
        worker
            .on_dead(|_| {
                // Its calls are gone. The server starts this program again and everybody
                // connects to it anew.
                tracing::error!("a media worker died");
                std::process::exit(1);
            })
            .detach();

        let listen = |protocol| TransportListenInfo {
            protocol,
            ip: config.address,
            announced_address: None,
            expose_internal_ip: None,
            port: Some(port),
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
            .await?;
        Ok(Self { worker, server })
    }

    pub async fn open_router(&self) -> Result<Router> {
        Ok(self
            .worker
            .create_router(RouterOptions::new(crate::codecs::all()))
            .await?)
    }
}
