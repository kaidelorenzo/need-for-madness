//! Own the output stream off the game thread, including during device changes.
use bevy::prelude::warn;
use rodio::{
    DeviceSinkBuilder, DeviceSinkError, MixerDeviceSink,
    cpal::{self, StreamError, traits::HostTrait},
    mixer::Mixer,
};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const CHECK_INTERVAL: Duration = Duration::from_secs(1);

struct Device {
    stream: MixerDeviceSink,
    #[cfg(windows)]
    endpoint: cpal::Device,
    errors: mpsc::Receiver<StreamError>,
}

impl Device {
    fn open() -> Result<Self, DeviceSinkError> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or(DeviceSinkError::NoDevice)?;
        #[cfg(windows)]
        let endpoint = device.clone();
        let (tx, errors) = mpsc::sync_channel(1);
        let mut stream = DeviceSinkBuilder::from_device(device)?
            .with_error_callback(move |error| {
                if !matches!(error, StreamError::BufferUnderrun) {
                    // The worker may already have replaced this stream.
                    let _ = tx.try_send(error);
                }
            })
            .open_sink_or_fallback()?;
        stream.log_on_drop(false);
        Ok(Self {
            stream,
            #[cfg(windows)]
            endpoint,
            errors,
        })
    }

    fn healthy(&self) -> bool {
        stream_healthy(&self.errors, CHECK_INTERVAL, || {
            // WASAPI can stop delivering buffers without a final error callback.
            #[cfg(windows)]
            {
                use cpal::platform::DeviceInner::Wasapi;
                let default = cpal::default_host().default_output_device();
                matches!(
                    (self.endpoint.as_inner(), default.as_ref().map(cpal::Device::as_inner)),
                    (Wasapi(active), Some(Wasapi(current))) if active == current
                )
            }
            #[cfg(not(windows))]
            true
        })
    }
}

fn stream_healthy(
    errors: &mpsc::Receiver<StreamError>,
    interval: Duration,
    is_default: impl FnOnce() -> bool,
) -> bool {
    match errors.recv_timeout(interval) {
        Ok(error) => {
            warn!(%error, "Audio stream failed, reopening default output");
            false
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => false,
        Err(mpsc::RecvTimeoutError::Timeout) => is_default(),
    }
}

// Opening and dropping streams can block. The game thread only sees the most
// recent mixer, even when several devices change while the window is idle.
pub(super) fn monitor(tx: &async_channel::Sender<Option<Mixer>>) {
    let mut reported = false;
    while !tx.is_closed() {
        let attempt = Instant::now();
        match Device::open() {
            Ok(device) => {
                if tx.force_send(Some(device.stream.mixer().clone())).is_err() {
                    return;
                }
                reported = false;
                while !tx.is_closed() && device.healthy() {}
                if tx.force_send(None).is_err() {
                    return;
                }
            }
            Err(error) => {
                if !reported {
                    warn!(%error, "Waiting for a default audio output");
                    reported = true;
                }
            }
        }
        // Bound retries even if the OS repeatedly returns a broken device.
        thread::sleep(CHECK_INTERVAL.saturating_sub(attempt.elapsed()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_errors_and_silent_default_changes_trigger_recovery() {
        let (tx, rx) = mpsc::sync_channel(1);
        assert!(stream_healthy(&rx, Duration::ZERO, || true));
        assert!(!stream_healthy(&rx, Duration::ZERO, || false));
        for error in [
            StreamError::DeviceNotAvailable,
            StreamError::StreamInvalidated,
        ] {
            tx.send(error).unwrap();
            assert!(!stream_healthy(&rx, Duration::ZERO, || true));
        }
        drop(tx);
        assert!(!stream_healthy(&rx, Duration::ZERO, || true));
    }
}
