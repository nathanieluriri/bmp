//! Output device enumeration and selection.
//!
//! The hub must let the user pick *which* endpoint receives BMP audio, because
//! that choice is what routes the stream to Bluetooth headphones (the spec keeps
//! Bluetooth itself under Windows control; BMP only selects the endpoint).

use bmp_common::{PcmFormat, SampleFormat};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// Backend name used as a stable-ish identifier. Windows device ids change
    /// across reconnects, so the UI matches on `name` first.
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub channels: u16,
    pub sample_rates: Vec<u32>,
    pub backend: String,
}

impl DeviceInfo {
    /// Human summary used directly by the desktop UI's device dropdown.
    pub fn summary(&self) -> String {
        let rates = if self.sample_rates.is_empty() {
            "n/a".to_string()
        } else if self.sample_rates.len() == 1 {
            format!("{} Hz", self.sample_rates[0])
        } else {
            format!(
                "{}..{} Hz",
                self.sample_rates[0],
                self.sample_rates[self.sample_rates.len() - 1]
            )
        };
        format!(
            "{} ({} ch, {}){}",
            self.name,
            self.channels,
            rates,
            if self.is_default { " [default]" } else { "" }
        )
    }

    /// Pick the format BMP renders in, preferring the canonical 48 kHz.
    /// `None` means the endpoint is unusable for BMP.
    pub fn choose_format(&self) -> Option<PcmFormat> {
        if self.channels < 2 {
            return None;
        }
        let rate = if self.sample_rates.contains(&48_000) {
            48_000
        } else if !self.sample_rates.is_empty() {
            // Higher rates only cost CPU in the resampler; Bluetooth devices are
            // almost always 44.1/48 kHz.
            *self.sample_rates.iter().max().unwrap()
        } else {
            48_000
        };
        Some(PcmFormat {
            sample_rate: rate,
            channels: 2,
            format: SampleFormat::F32,
        })
    }
}

/// What the UI shows for the currently selected output.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputStatus {
    pub device: Option<DeviceInfo>,
    pub format: Option<PcmFormat>,
    /// True when the engine must resample because the device is not 48 kHz.
    pub resampling: bool,
    pub error: Option<String>,
}

/// List available outputs. Empty (not an error) when no backend exists, which is
/// the normal case in a headless container or on a machine without audio hardware.
pub fn list_devices() -> Vec<DeviceInfo> {
    #[cfg(feature = "device")]
    {
        devices_backend::list()
    }
    #[cfg(not(feature = "device"))]
    {
        Vec::new()
    }
}

/// The system default output, if any.
pub fn default_device() -> Option<DeviceInfo> {
    #[cfg(feature = "device")]
    {
        devices_backend::default()
    }
    #[cfg(not(feature = "device"))]
    {
        None
    }
}

/// Resolve a device by name, falling back to the default endpoint.
pub fn select_device(name: Option<&str>) -> Option<DeviceInfo> {
    let devices = list_devices();
    if let Some(n) = name {
        if let Some(hit) = devices.iter().find(|d| d.name == n) {
            return Some(hit.clone());
        }
    }
    devices.into_iter().find(|d| d.is_default).or_else(default_device)
}

/// Follows the system default output from its own thread, because asking the OS
/// can take milliseconds the network and mix threads do not have.
pub struct DefaultWatch {
    current: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    alive: std::sync::Arc<()>,
}

impl DefaultWatch {
    pub fn spawn() -> Self {
        let current = std::sync::Arc::new(std::sync::Mutex::new(None));
        let alive = std::sync::Arc::new(());
        #[cfg(feature = "device")]
        {
            let (slot, alive) = (current.clone(), std::sync::Arc::downgrade(&alive));
            let _ = std::thread::Builder::new()
                .name("bmp-device-watch".into())
                .spawn(move || {
                    while alive.strong_count() > 0 {
                        let name = devices_backend::default_name();
                        if let Ok(mut s) = slot.lock() {
                            *s = name;
                        }
                        std::thread::sleep(std::time::Duration::from_secs(1));
                    }
                });
        }
        Self { current, alive }
    }

    pub fn current(&self) -> Option<String> {
        debug_assert!(std::sync::Arc::strong_count(&self.alive) == 1);
        self.current.lock().ok().and_then(|c| c.clone())
    }
}

#[cfg(feature = "device")]
mod devices_backend {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait};

    pub fn default_name() -> Option<String> {
        cpal::default_host().default_output_device()?.name().ok()
    }

    fn describe(device: &cpal::Device, is_default: bool) -> DeviceInfo {
        let name = device.name().unwrap_or_else(|_| "unknown device".into());
        let mut channels = 0u16;
        let mut rates: Vec<u32> = Vec::new();

        if let Ok(configs) = device.supported_output_configs() {
            for cfg in configs {
                let min = cfg.min_sample_rate().0;
                let max = cfg.max_sample_rate().0;
                channels = channels.max(cfg.channels());
                for r in [44_100u32, 48_000, 88_200, 96_000, 192_000] {
                    if r >= min && r <= max && !rates.contains(&r) {
                        rates.push(r);
                    }
                }
                if min == max && !rates.contains(&min) {
                    rates.push(min);
                }
            }
        }
        rates.sort_unstable();

        if channels == 0 {
            channels = device
                .default_output_config()
                .map(|c| c.channels())
                .unwrap_or(2);
        }

        DeviceInfo {
            id: name.clone(),
            name,
            is_default,
            channels,
            sample_rates: rates,
            backend: cpal::default_host().id().name().to_string(),
        }
    }

    pub fn list() -> Vec<DeviceInfo> {
        let host = cpal::default_host();
        let default_name = host
            .default_output_device()
            .map(|d| d.name().unwrap_or_else(|_| "unknown device".into()));
        let mut out: Vec<DeviceInfo> = host
            .output_devices()
            .map(|it| {
                it
                    .map(|d| {
                        let is_default = Some(d.name().unwrap_or_else(|_| String::new())) == default_name;
                        describe(&d, is_default)
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.name.cmp(&b.name)));
        out
    }

    pub fn default() -> Option<DeviceInfo> {
        let host = cpal::default_host();
        let device = host.default_output_device()?;
        Some(describe(&device, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(channels: u16, rates: &[u32]) -> DeviceInfo {
        DeviceInfo {
            id: "x".into(),
            name: "Test".into(),
            is_default: false,
            channels,
            sample_rates: rates.to_vec(),
            backend: "test".into(),
        }
    }

    #[test]
    fn prefers_48k_when_supported() {
        let d = dev(2, &[44_100, 48_000, 96_000]);
        let f = d.choose_format().unwrap();
        assert_eq!(f.sample_rate, 48_000);
        assert_eq!(f.channels, 2);
        assert!(d.choose_format().unwrap().is_standard());
    }

    #[test]
    fn falls_back_to_highest_supported_rate() {
        assert_eq!(dev(2, &[44_100]).choose_format().unwrap().sample_rate, 44_100);
        assert_eq!(dev(2, &[]).choose_format().unwrap().sample_rate, 48_000);
        assert_eq!(
            dev(2, &[44_100, 96_000]).choose_format().unwrap().sample_rate,
            96_000
        );
    }

    #[test]
    fn mono_devices_are_rejected() {
        // BMP mixes stereo; a mono endpoint would silently lose a channel.
        assert!(dev(1, &[48_000]).choose_format().is_none());
    }

    #[test]
    fn summary_is_readable_and_marks_default() {
        let mut d = dev(2, &[44_100, 48_000]);
        d.is_default = true;
        let s = d.summary();
        assert!(s.contains("44100..48000 Hz"), "{s}");
        assert!(s.contains("[default]"));
        assert!(dev(2, &[48_000]).summary().contains("48000 Hz"));
        assert!(dev(2, &[]).summary().contains("n/a"));
        assert!(!dev(2, &[48_000]).summary().contains("[default]"));
    }

    #[test]
    fn serialises_for_the_flutter_layer() {
        let d = dev(2, &[48_000]);
        let j = serde_json::to_string(&d).unwrap();
        assert!(j.contains("\"sample_rates\":[48000]"), "{j}");
    }

    #[test]
    fn enumeration_never_panics_without_hardware() {
        // Headless container: empty list, no panic, no error.
        let _ = list_devices();
        let _ = default_device();
        let _ = select_device(Some("nothing"));
    }
}
