use super::*;
use serde_json::Value;

const SHARED_ID: &str = "1720010000000";
const PHONE_ID: &str = "1720010000001";
const DESKTOP_ID: &str = "1720010000002";

fn group_file(root: &Path, id: &str, current: &str, history: &[&str]) {
    let group = serde_json::json!({
        "id": id,
        "name": "Group fixture",
        "members": ["Fixture card.png"],
        "chat_id": current,
        "chats": history,
    });
    put(root, &format!("groups/{id}.json"), &group.to_string());
}

fn history_file(root: &Path, id: &str, body: &str) {
    let header = serde_json::json!({
        "user_name": "unused",
        "character_name": "unused",
        "chat_metadata": { "integrity": "fixture-conversation" },
    });
    let message = serde_json::json!({ "name": "Fixture", "mes": body, "is_user": false });
    put(
        root,
        &format!("group chats/{id}.jsonl"),
        &format!("{header}\n{message}\n"),
    );
}

fn open_group_history(root: &Path, group: &str) -> (String, Vec<String>) {
    let manifest: Value =
        serde_json::from_slice(&fs::read(root.join(format!("groups/{group}.json"))).unwrap())
            .unwrap();
    assert_eq!(manifest["id"], group);
    let active = manifest["chat_id"].as_str().unwrap().to_owned();
    let ids = manifest["chats"].as_array().unwrap();
    assert!(ids.iter().any(|id| id.as_str() == Some(active.as_str())));
    let messages = ids.iter().map(|id| {
        let id = id.as_str().unwrap();
        let path = root.join(format!("group chats/{id}.jsonl"));
        let data = fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("Group menu cannot open {}: {err}", path.display()));
        let header: Value = serde_json::from_str(data.lines().next().unwrap()).unwrap();
        assert!(header["chat_metadata"]["integrity"].is_string());
        let row: Value = serde_json::from_str(data.lines().nth(1).unwrap()).unwrap();
        row["mes"].as_str().unwrap().to_owned()
    });
    let mut messages: Vec<_> = messages.collect();
    messages.sort();
    (active, messages)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_peers_keep_group_chat_forks_openable_without_duplicating_the_group() {
    let temp = tempfile::tempdir().unwrap();
    let phone = temp.path().join("phone/default-user");
    let desktop = temp.path().join("desktop/default-user");
    let a = LanPeerStore::new(phone.clone(), HostPlatform::Ios);
    let b = LanPeerStore::new(desktop.clone(), HostPlatform::Windows);
    let ai = a.load_or_create_identity().await.unwrap();
    let bi = b.load_or_create_identity().await.unwrap();
    let (x, _) = service(&phone, &a);
    let (y, _) = service(&desktop, &b);
    let mut sx = start(&phone, &a, &x, 0).await;
    let mut sy = start(&desktop, &b, &y, 0).await;
    pair(&a, &bi, sy.addr.port(), &sy.spki_sha256).await;
    pair(&b, &ai, sx.addr.port(), &sx.spki_sha256).await;
    let select = |peer: &LanSyncIdentity| ContinuitySelection {
        device_ids: vec![peer.device_id.to_string()],
        chats: false,
        characters: false,
        worlds: false,
        dataset_ids: vec!["chat.group.metadata".into(), "chat.group.history".into()],
        ..Default::default()
    };
    x.select(select(&bi)).await.unwrap();
    y.select(select(&ai)).await.unwrap();
    x.enable(true).await.unwrap();
    y.enable(true).await.unwrap();
    group_file(&phone, SHARED_ID, "shared", &["shared"]);
    history_file(&phone, "shared", "common history");
    group_file(&phone, PHONE_ID, "only-phone", &["only-phone"]);
    history_file(&phone, "only-phone", "phone group");
    group_file(&desktop, DESKTOP_ID, "only-desktop", &["only-desktop"]);
    history_file(&desktop, "only-desktop", "desktop group");
    x.activity(false, true).await.unwrap();
    y.activity(false, true).await.unwrap();
    tokio::join!(idle(&x), idle(&y));
    assert_eq!(run(&x).await, "synced");
    for root in [&phone, &desktop] {
        assert_eq!(open_group_history(root, SHARED_ID).1, ["common history"]);
        assert_eq!(open_group_history(root, PHONE_ID).1, ["phone group"]);
        assert_eq!(open_group_history(root, DESKTOP_ID).1, ["desktop group"]);
    }

    history_file(&phone, "shared", "phone continued");
    history_file(&desktop, "shared", "desktop continued");
    assert_eq!(
        tokio::join!(run(&x), run(&y)),
        ("synced".into(), "synced".into()),
    );
    for _ in 0..3 {
        for root in [&phone, &desktop] {
            let (active, messages) = open_group_history(root, SHARED_ID);
            assert_eq!(active, "shared");
            assert_eq!(messages, ["desktop continued", "phone continued"]);
            assert_eq!(fs::read_dir(root.join("groups")).unwrap().count(), 3);
            assert_eq!(fs::read_dir(root.join("group chats")).unwrap().count(), 4);
        }
        assert_eq!(run(&x).await, "synced");
    }
    sx.retire().await;
    sy.retire().await;
}
