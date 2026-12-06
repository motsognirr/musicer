use crate::{AudioError, OpenBackend, Stream, StreamInfo};
use jack::{AudioOut, Client, ClientOptions, Control, Port, PortFlags, ProcessScope};
use musicer_engine_api::{AudioCallback, EngineStatus};
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub(crate) struct JackBackend {
    client: Client,
    left: Port<AudioOut>,
    right: Port<AudioOut>,
    info: StreamInfo,
}

pub(crate) fn open() -> Result<JackBackend, AudioError> {
    let err = |e: jack::Error| AudioError::Jack(e.to_string());
    let (client, _status) =
        Client::new("Musicer", ClientOptions::NO_START_SERVER).map_err(|e| {
            AudioError::Jack(format!("no JACK or PipeWire-JACK server available ({e})"))
        })?;
    let left = client
        .register_port("out_L", AudioOut::default())
        .map_err(err)?;
    let right = client
        .register_port("out_R", AudioOut::default())
        .map_err(err)?;
    let info = StreamInfo {
        backend: crate::BackendKind::Jack,
        device: client.name().to_owned(),
        sample_rate: client.sample_rate(),
        buffer_size: client.buffer_size(),
    };
    Ok(JackBackend {
        client,
        left,
        right,
        info,
    })
}

struct Process {
    callback: Box<dyn AudioCallback>,
    left: Port<AudioOut>,
    right: Port<AudioOut>,
}

impl jack::ProcessHandler for Process {
    fn process(&mut self, _: &Client, ps: &ProcessScope) -> Control {
        let l = self.left.as_mut_slice(ps);
        let r = self.right.as_mut_slice(ps);
        let mut outs: [&mut [f32]; 2] = [l, r];
        self.callback.process(&mut outs);
        Control::Continue
    }
}

struct Notifications {
    status: Arc<EngineStatus>,
}

impl jack::NotificationHandler for Notifications {
    fn xrun(&mut self, _: &Client) -> Control {
        self.status.xruns.fetch_add(1, Ordering::Relaxed);
        Control::Continue
    }
}

impl OpenBackend for JackBackend {
    fn info(&self) -> &StreamInfo {
        &self.info
    }

    fn start(
        self: Box<Self>,
        callback: Box<dyn AudioCallback>,
        status: Arc<EngineStatus>,
    ) -> Result<Stream, AudioError> {
        let JackBackend {
            client,
            left,
            right,
            info,
        } = *self;
        let name = client.name().to_owned();
        let active = client
            .activate_async(
                Notifications { status },
                Process {
                    callback,
                    left,
                    right,
                },
            )
            .map_err(|e| AudioError::Jack(e.to_string()))?;
        // Connect to the first two physical playback ports.
        let c = active.as_client();
        let playback = c.ports(
            None,
            Some("32 bit float mono audio"),
            PortFlags::IS_INPUT | PortFlags::IS_PHYSICAL,
        );
        for (port, dest) in ["out_L", "out_R"]
            .iter()
            .zip(playback.iter().cycle().take(2))
        {
            if let Err(e) = c.connect_ports_by_name(&format!("{name}:{port}"), dest) {
                tracing::warn!("could not connect {port} to {dest}: {e}");
            }
        }
        if playback.is_empty() {
            tracing::warn!("JACK has no physical playback ports; connect Musicer manually");
        }
        Ok(Stream::new(info, Box::new(active)))
    }
}
