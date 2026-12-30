use super::backup_transfer::{pair, service};
use super::*;
mod catalog_case;
mod group_case;
use std::{fs, path::Path};
use tt_contracts::{continuity::ContinuitySelection, host::HostPlatform};
use tt_ports::continuity::ContinuityService;

fn put(root: &Path, name: &str, data: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}
fn book(body: &str) -> String {
    serde_json::json!({"entries":{"0":{"uid":0,"content":body}},"extension":{"retain":true}})
        .to_string()
}
fn chat(name: &str, body: &str) -> String {
    format!(
        "{}\n{}",
        serde_json::json!({"chat_metadata":{"integrity":"id","world_info":name}}),
        serde_json::json!({"mes":body})
    )
}
fn contents(path: &Path) -> Vec<String> {
    let mut out: Vec<_> = fs::read_dir(path)
        .unwrap()
        .map(|e| fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    out.sort();
    out
}
async fn idle(s: &Continuity) -> String {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let state = s.status().await.unwrap().state;
            if state != "syncing" {
                return state;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("merge stalled")
}
async fn run(s: &Continuity) -> String {
    s.sync_now().await.unwrap();
    idle(s).await
}
async fn start(
    user: &Path,
    store: &LanPeerStore,
    svc: &Arc<Continuity>,
    port: u16,
) -> LanSyncServerHandle {
    spawn_with_continuity(
        ([127, 0, 0, 1], port).into(),
        user.parent().unwrap().to_path_buf(),
        store.clone(),
        noop_inbound(),
        recording_events(),
        crate::sync::workspace::empty_database_access(),
        Some(svc.clone()),
    )
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_native_peers_merge_and_recover() {
    let temp = tempfile::tempdir().unwrap();
    let phone = temp.path().join("mobile/default-user");
    let pc = temp.path().join("desktop/default-user");
    let a = LanPeerStore::new(phone.clone(), HostPlatform::Ios);
    let b = LanPeerStore::new(pc.clone(), HostPlatform::Windows);
    let ai = a.load_or_create_identity().await.unwrap();
    let bi = b.load_or_create_identity().await.unwrap();
    let (x, _) = service(&phone, &a);
    let (y, _) = service(&pc, &b);
    let mut sx = start(&phone, &a, &x, 0).await;
    let mut sy = start(&pc, &b, &y, 0).await;
    pair(&a, &bi, sy.addr.port(), &sy.spki_sha256).await;
    pair(&b, &ai, sx.addr.port(), &sx.spki_sha256).await;
    let choice = |peer: &LanSyncIdentity, worlds| ContinuitySelection {
        device_ids: vec![peer.device_id.to_string()],
        worlds,
        ..Default::default()
    };
    let old: ContinuitySelection =
        serde_json::from_str(r#"{"deviceIds":[],"chats":true,"characters":true}"#).unwrap();
    assert!(!old.worlds);
    x.select(choice(&bi, false)).await.unwrap();
    y.select(choice(&ai, true)).await.unwrap();
    x.enable(true).await.unwrap();
    y.enable(true).await.unwrap();
    put(&phone, "worlds/BIMBO.json", &book("phone"));
    put(&pc, "worlds/Bimbo.json", &book("computer"));
    put(&pc, "worlds/BIMBO (1).json", &book("third"));
    let story = "chats/Hero/route.jsonl";
    put(&phone, story, &chat("", "base"));
    put(&pc, "chats/Hero/pc.jsonl", &chat("Bimbo", "from pc"));
    put(
        &phone,
        "chats/Hero/phone.jsonl",
        &chat("BIMBO", "from phone"),
    );
    x.activity(false, true).await.unwrap();
    y.activity(false, true).await.unwrap();
    tokio::join!(idle(&x), idle(&y));
    assert_eq!(run(&y).await, "partial");
    assert_eq!(contents(&phone.join("worlds")).len(), 1);
    assert_eq!(contents(&pc.join("worlds")).len(), 2);
    assert_eq!(
        fs::read_to_string(pc.join(story)).unwrap(),
        chat("", "base")
    );
    assert_eq!(contents(&phone.join("chats/Hero")).len(), 3);
    assert_eq!(contents(&pc.join("chats/Hero")).len(), 3);
    x.select(choice(&bi, true)).await.unwrap();
    assert_eq!(idle(&x).await, "synced");
    let mut expected = vec![book("phone"), book("computer"), book("third")];
    expected.sort();
    for root in [&phone, &pc] {
        assert_eq!(contents(&root.join("worlds")), expected);
        for (source, label) in [("pc", "computer"), ("phone", "phone")] {
            let raw = fs::read_to_string(root.join(format!("chats/Hero/{source}.jsonl"))).unwrap();
            let head: serde_json::Value =
                serde_json::from_str(raw.lines().next().unwrap()).unwrap();
            let name = head["chat_metadata"]["world_info"].as_str().unwrap();
            assert_eq!(
                fs::read_to_string(root.join(format!("worlds/{name}.json"))).unwrap(),
                book(label)
            );
        }
    }
    put(&pc, story, &chat("", "pc continued"));
    put(&phone, "worlds/new.json", &book("another"));
    assert_eq!(run(&y).await, "synced");
    assert_eq!(
        fs::read_to_string(phone.join(story)).unwrap(),
        chat("", "pc continued")
    );
    assert_eq!(
        fs::read_to_string(pc.join("worlds/new.json")).unwrap(),
        book("another")
    );
    // A persisted interruption is a real branch, including the active swipe and its marker.
    let interrupted = r#"{"mes":"route P","swipes":["route P","other"],"swipe_id":0,"extra":{"veridis_incomplete":true}}"#;
    put(
        &phone,
        story,
        &format!("{}\n{interrupted}", chat("", "pc continued")),
    );
    put(&pc, story, &chat("", "route C"));
    put(&phone, "worlds/new.json", &book("P1"));
    put(&pc, "worlds/new.json", &book("C1"));
    assert_eq!(
        tokio::join!(run(&x), run(&y)),
        ("synced".into(), "synced".into())
    );
    for _ in 0..2 {
        for root in [&phone, &pc] {
            let routes = contents(&root.join("chats/Hero"));
            assert_eq!(routes.len(), 4, "{routes:?}");
            assert!(
                routes.iter().any(|r| r.contains("route C"))
                    && routes.iter().any(|r| r.lines().last() == Some(interrupted))
            );
            let worlds = contents(&root.join("worlds"));
            assert_eq!(worlds.len(), 5, "{worlds:?}");
            assert!(worlds.contains(&book("P1")) && worlds.contains(&book("C1")));
        }
        assert_eq!(
            tokio::join!(run(&x), run(&y)),
            ("synced".into(), "synced".into())
        );
    }
    x.activity(true, true).await.unwrap();
    put(&pc, "worlds/deferred.json", &book("later"));
    assert_ne!(run(&y).await, "synced");
    assert!(!phone.join("worlds/deferred.json").exists());
    x.activity(false, true).await.unwrap();
    assert_eq!(idle(&x).await, "synced");
    assert!(phone.join("worlds/deferred.json").exists());
    let port = sx.addr.port();
    sx.retire().await;
    // x can still reach y, but y cannot call x back. Never report success.
    let last = x.status().await.unwrap().last_sync_ms;
    assert_eq!(run(&x).await, "partial");
    assert_eq!(x.status().await.unwrap().last_sync_ms, last);
    put(&phone, "worlds/offline.json", &book("offline"));
    put(&pc, "chats/Hero/offline.jsonl", &chat("", "offline"));
    assert_ne!(run(&y).await, "synced");
    let (reopened, _) = service(&phone, &a);
    assert!(reopened.status().await.unwrap().selection.worlds);
    sx = start(&phone, &a, &reopened, port).await;
    reopened.activity(false, true).await.unwrap();
    assert_eq!(idle(&reopened).await, "synced");
    for root in [&phone, &pc] {
        assert_eq!(contents(&root.join("worlds")).len(), 7);
        assert_eq!(contents(&root.join("chats/Hero")).len(), 5);
        assert!(
            contents(&root.join("chats/Hero"))
                .iter()
                .any(|r| r.lines().last() == Some(interrupted))
        );
        assert!(
            root.join("worlds/offline.json").exists()
                && root.join("chats/Hero/offline.jsonl").exists()
        );
    }
    reopened
        .select(ContinuitySelection::default())
        .await
        .unwrap();
    put(&pc, "worlds/unselected.json", &book("private"));
    assert_ne!(run(&y).await, "synced");
    assert!(!phone.join("worlds/unselected.json").exists());
    sx.retire().await;
    sy.retire().await;
}
