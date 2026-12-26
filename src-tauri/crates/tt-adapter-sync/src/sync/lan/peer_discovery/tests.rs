use super::*;

#[derive(Default)]
struct RecordingHost {
    snapshots: Mutex<Vec<Vec<LanDiscoveredDevice>>>,
}

#[async_trait]
impl LanDiscoveryHost for RecordingHost {
    async fn set_enabled(&self, _enabled: bool) -> Result<(), DomainError> {
        Ok(())
    }

    fn publish_changed(&self, devices: Vec<LanDiscoveredDevice>) {
        self.snapshots.lock().unwrap().push(devices);
    }
}

fn announcement(name: &str) -> LanDiscoveryAnnouncement {
    LanDiscoveryAnnouncement {
        device_id: DeviceId::new(uuid::Uuid::new_v4().to_string()).unwrap(),
        device_name: name.to_string(),
        platform: Some("android".to_string()),
        port: 56000,
        spki_sha256: "a".repeat(43),
    }
}

#[test]
fn discovery_preserves_unicode_names_and_remaining_interfaces_when_a_service_disappears() {
    let host = Arc::new(RecordingHost::default());
    let discovery = LanPeerDiscovery::new(host.clone());
    let scan = Scan::new(None);
    let original = announcement(&"🦀".repeat(64));
    let mut txt = txt_properties(&original)
        .into_iter()
        .collect::<HashMap<_, _>>();
    let device = decode_device(original.port, |key| txt.get(key).map(Vec::as_slice)).unwrap();
    assert_eq!(device.device_name, original.device_name);
    txt.remove("spki");
    assert!(decode_device(original.port, |key| txt.get(key).map(Vec::as_slice)).is_err());

    let first = vec!["192.168.1.10".parse().unwrap()];
    let second = vec!["192.168.1.20".parse().unwrap()];
    scan.update("wifi", Some((device.clone(), first.clone())));
    scan.update("wifi", Some((device.clone(), first)));
    discovery.inner.publish(scan.snapshot());
    discovery.inner.publish(scan.snapshot());
    assert_eq!(host.snapshots.lock().unwrap().len(), 1);
    scan.update("ethernet", Some((device.clone(), second.clone())));
    discovery.inner.publish(scan.snapshot());
    assert!(discovery.paired_urls(&device.device_id, "wrong").is_empty());
    assert_eq!(
        discovery.paired_urls(&device.device_id, &device.spki_sha256),
        ["https://192.168.1.10:56000", "https://192.168.1.20:56000",]
    );

    let mut renamed = device.clone();
    renamed.device_name = "新设备名".to_string();
    renamed.platform = Some("ios".to_string());
    scan.update("ethernet", Some((renamed, second)));
    let snapshot = scan.snapshot();
    assert_eq!(snapshot.len(), 1);
    assert_eq!(snapshot[0].device_name, "新设备名");
    assert_eq!(snapshot[0].platform.as_deref(), Some("ios"));
    scan.update("wifi", None);
    discovery.inner.publish(scan.snapshot());
    assert_eq!(
        discovery.candidate_urls(&device.device_id),
        ["https://192.168.1.20:56000"]
    );
    scan.update("ethernet", None);
    assert!(scan.snapshot().is_empty());
    // A new query must expire devices that disappeared without a goodbye.
    discovery.inner.publish(Scan::new(None).snapshot());
    assert!(discovery.snapshot().is_empty());
}

#[cfg(target_os = "macos")]
#[path = "mdns.rs"]
mod mdns;

#[test]
fn a_conflicting_advertisement_cannot_inject_an_address_into_a_trusted_peer() {
    let scan = Scan::new(None);
    let trusted = announcement("Desktop");
    let mut other = trusted.clone();
    other.spki_sha256 = "b".repeat(43);
    scan.update(
        "other",
        Some((other, vec!["192.168.1.42".parse().unwrap()])),
    );
    scan.update(
        "desktop",
        Some((trusted.clone(), vec!["192.168.1.10".parse().unwrap()])),
    );
    let discovery = LanPeerDiscovery::new(Arc::new(RecordingHost::default()));
    discovery.inner.publish(scan.snapshot());
    assert_eq!(
        discovery.paired_urls(&trusted.device_id, &trusted.spki_sha256),
        ["https://192.168.1.10:56000"]
    );
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires access to local multicast networking"]
async fn system_bonjour_and_portable_mdns_discover_rename_and_remove_each_other() {
    let apple = LanPeerDiscovery::new(Arc::new(RecordingHost::default()));
    let apple_device = announcement("Apple discovery test");
    let mut portable_device = announcement("Portable discovery test");
    let mut portable = mdns::start().unwrap();
    apple.set_local_device(apple_device.clone()).await.unwrap();
    portable.announce(&portable_device).await.unwrap();
    for (apple_name, portable_name) in [
        (
            apple_device.device_name.clone(),
            portable_device.device_name.clone(),
        ),
        ("已改名的 Apple 设备".into(), "🦀".repeat(64)),
    ] {
        apple.set_device_name(&apple_name).await.unwrap();
        portable_device.device_name = portable_name.clone();
        portable.announce(&portable_device).await.unwrap();
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let scan = Scan::new(Some(portable_device.device_id.clone()));
                let (nearby, ()) =
                    tokio::try_join!(apple.discover_devices(), portable.browse(&scan)).unwrap();
                if nearby.iter().any(|d| {
                    d.device_id == portable_device.device_id && d.device_name == portable_name
                }) && scan
                    .snapshot()
                    .iter()
                    .any(|d| d.device_id == apple_device.device_id && d.device_name == apple_name)
                {
                    break;
                }
            }
        })
        .await
        .expect("device discovery update");
    }
    apple.stop().await.unwrap();
    let scan = Scan::new(Some(portable_device.device_id.clone()));
    portable.browse(&scan).await.unwrap();
    assert!(
        !scan
            .snapshot()
            .iter()
            .any(|d| d.device_id == apple_device.device_id)
    );
    assert!(
        apple
            .discover_devices()
            .await
            .unwrap()
            .iter()
            .any(|d| d.device_id == portable_device.device_id)
    );
    portable.stop().await.unwrap();
    assert!(
        !apple
            .discover_devices()
            .await
            .unwrap()
            .iter()
            .any(|d| d.device_id == portable_device.device_id)
    );
    apple.stop().await.unwrap();
}
