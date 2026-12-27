//! The exact calls the apps make, against a real hub and a real uplink in one
//! process. One test, because the bridge holds one hub and one uplink.

use bmp_bridge::api::*;
use bmp_bridge::native;
use bmp_networking::uplink::UplinkConfig;
use bmp_networking::{SenderConfig, SenderState, Uplink};
use std::time::Duration;

async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    for _ in 0..500 {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_can_be_a_hub_or_a_source_but_not_both() {
    let dir = std::env::temp_dir().join(format!("bmp-bridge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = |n: &str| dir.join(n).display().to_string();
    assert!(!hub_state().running);
    assert_eq!(source_state().state, "idle");

    let hub = start_hub(HubStartDto {
        port: 48_191,
        name: "Test hub".into(),
        store_path: path("peers.json"),
        record_path: path("mix.wav"),
        announce: false,
        ..Default::default()
    })
    .await
    .unwrap();
    assert!(hub.running);

    let to_self = SourceStartDto {
        hub: "127.0.0.1:48191".into(),
        ..Default::default()
    };
    let refused = start_source(to_self.clone()).await.unwrap_err();
    assert!(refused.contains("receiving"), "{refused}");

    // Another device, so not through the bridge's own source slot.
    let id = bmp_common::Identity::from_label("bridge-phone");
    let up = Uplink::spawn(UplinkConfig {
        sender: SenderConfig::new("127.0.0.1:48191".parse().unwrap(), "Pixel 8"),
        device_id: id.device_id(),
        identity: id,
        pins: None,
    });
    until("the pairing request", || !hub_state().pending.is_empty()).await;
    let ask = hub_state().pending[0].clone();
    until("the code", || up.state().sas == ask.sas).await;
    approve(ask.device_id.clone()).unwrap();
    until("live", || up.state().state == SenderState::Live).await;
    // A tone, not a constant: Opus removes DC.
    let tone: Vec<f32> = (0..960)
        .map(|i| 0.4 * ((i / 2) as f32 * std::f32::consts::TAU / 48.0).sin())
        .collect();
    for _ in 0..30 {
        up.push(&tone);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    until("sound", || hub_state().peers[0].level > 0.1).await;
    assert!(hold_peer(ask.device_id.clone(), true).unwrap());
    assert!(hub_state().peers[0].held);
    assert!(hold_all(false).unwrap());
    assert!(!hub_state().peers[0].held);
    stop_hub().await.unwrap();
    until("the goodbye", || up.state().state == SenderState::Lost).await;
    up.stop();
    assert!(std::path::Path::new(&path("mix.wav")).exists());

    assert_eq!(native::push_captured(&[0; 960]), -1, "nobody is sending");
    let s = start_source(to_self).await.unwrap();
    assert!(s.running);
    assert_eq!(native::push_captured(&[1000; 1920]), 0);
    assert!(source_state().level > 0.0);
    pause_source(true);
    assert!(source_state().paused);
    let refused = start_hub(HubStartDto::default()).await.unwrap_err();
    assert!(refused.contains("sending"), "{refused}");
    stop_source().await.unwrap();
    assert_eq!(source_state().state, "idle");
    let _ = std::fs::remove_dir_all(&dir);
}
