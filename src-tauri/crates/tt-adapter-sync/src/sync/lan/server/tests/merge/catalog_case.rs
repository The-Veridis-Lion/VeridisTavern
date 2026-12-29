use super::*;
use crate::sync::lan::continuity::{native_dataset_ids, preferences::test_repo};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use tt_domain::models::settings::UserSettings;

fn png(label: &str, card: bool) -> Vec<u8> {
    let mut output = Vec::new();
    {
        let mut e = png::Encoder::new(&mut output, 1, 1);
        if card {
            e.add_text_chunk(
                "chara".into(),
                STANDARD.encode(json!({"name":label}).to_string()),
            )
            .unwrap();
        } else {
            e.add_itxt_chunk(
                "persona".into(),
                json!({"name":label,"description":{"description":label}}).to_string(),
            )
            .unwrap();
        }
        e.write_header().unwrap().write_image_data(&[32]).unwrap();
    }
    output
}
fn docs(label: &str) -> Vec<(String, Vec<u8>)> {
    let mut values = Vec::new();
    for dir in [
        "OpenAI Settings",
        "NovelAI Settings",
        "TextGen Settings",
        "KoboldAI Settings",
        "instruct",
        "context",
        "sysprompt",
        "reasoning",
        "QuickReplies",
        "themes",
        "movingUI",
        "user/workflows",
        "../_tauritavern/extension-store/test/kv/data",
    ] {
        let content = json!({"name":label,"field":label,"value":1234567890123456789u64});
        values.push((
            format!("{dir}/{label}.json"),
            content.to_string().into_bytes(),
        ));
    }
    for dir in [
        "characters",
        "User Avatars",
        "backgrounds",
        "assets/attachments",
        "user/images/test",
    ] {
        values.push((
            format!("{dir}/{label}.png"),
            png(label, dir == "characters"),
        ));
    }
    values.push((format!("user/files/{label}.txt"), label.as_bytes().to_vec()));
    values.push((
        format!("../_tauritavern/extension-store/test/blobs/data/{label}"),
        label.as_bytes().to_vec(),
    ));
    values.push((
        format!("chats/Hero/{label}.jsonl"),
        chat("", label).into_bytes(),
    ));
    values.push((format!("worlds/{label}.json"), book(label).into_bytes()));
    values
}
fn create(root: &Path, label: &str) {
    for (path, data) in docs(label) {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, data).unwrap();
    }
}
fn verify(root: &Path, label: &str) {
    for (path, data) in docs(label) {
        let file = root.join(path);
        assert_eq!(
            fs::read(&file).unwrap_or_else(|e| panic!("{file:?}: {e}")),
            data,
            "{file:?}"
        );
    }
}
fn choice(id: &LanSyncIdentity) -> ContinuitySelection {
    ContinuitySelection {
        device_ids: vec![id.device_id.to_string()],
        worlds: true,
        dataset_ids: native_dataset_ids()
            .into_iter()
            .filter(|s| {
                !matches!(
                    *s,
                    "chat.character.history" | "character.cards" | "world.info"
                )
            })
            .map(str::to_owned)
            .collect(),
        ..Default::default()
    }
}
async fn prefs(root: &Path, phone: bool) {
    let data = if phone {
        json!({"swipes":true,"amount_gen":287,"power_user":{"font_scale":1.25,"sort_field":"name","persona_auto_lock":true},"oai_settings":{"proxy_password":"LOCAL_ONLY"}})
    } else {
        json!({"power_user":{"trim_spaces":true,"fast_ui_mode":true,"charListGrid":true,"persona_show_notifications":true},"oai_settings":{"temp_openai":0.5}})
    };
    test_repo(root)
        .save_user_settings(UserSettings { data })
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn auto_merge_and_manual_off_use_one_real_dataset_selection() {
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
    for id in [
        "secrets.api_keys",
        "agent.llm_connections",
        "backups",
        "extensions.third_party",
        "../secrets.json",
    ] {
        let mut unsafe_choice = choice(&bi);
        unsafe_choice.dataset_ids.push(id.into());
        assert!(x.select(unsafe_choice).await.is_err());
    }
    x.select(choice(&bi)).await.unwrap();
    y.select(choice(&ai)).await.unwrap();
    prefs(&phone, true).await;
    prefs(&desktop, false).await;
    put(&phone, "secrets.json", "{}");
    put(&phone, "backups/chat_old.jsonl", "{}");
    put(
        &phone,
        "OpenAI Settings/credential.json",
        r#"{"proxy_password":"TEST_ONLY"}"#,
    );
    put(&phone, "user/files/.tmp-pending.txt", "tmp");
    x.enable(true).await.unwrap();
    y.enable(true).await.unwrap();
    x.activity(false, true).await.unwrap();
    y.activity(false, true).await.unwrap();
    tokio::join!(idle(&x), idle(&y));
    // Only native save/idle edges, no sync_now or manual action.
    x.activity(true, true).await.unwrap();
    y.activity(true, true).await.unwrap();
    create(&phone, "mobile");
    create(&desktop, "windows");
    x.activity(false, true).await.unwrap();
    y.activity(false, true).await.unwrap();
    assert_eq!(
        tokio::join!(idle(&x), idle(&y)),
        ("synced".into(), "synced".into())
    );
    for root in [&phone, &desktop] {
        verify(root, "mobile");
        verify(root, "windows");
        let data = test_repo(root)
            .load_user_settings()
            .await
            .unwrap()
            .settings
            .data;
        for (path, value) in [
            ("/swipes", json!(true)),
            ("/amount_gen", json!(287)),
            ("/power_user/font_scale", json!(1.25)),
            ("/power_user/sort_field", json!("name")),
            ("/power_user/persona_auto_lock", json!(true)),
            ("/power_user/trim_spaces", json!(true)),
            ("/power_user/fast_ui_mode", json!(true)),
            ("/power_user/charListGrid", json!(true)),
            ("/power_user/persona_show_notifications", json!(true)),
            ("/oai_settings/temp_openai", json!(0.5)),
        ] {
            assert_eq!(data.pointer(path), Some(&value), "{root:?} {path}");
        }
        assert_eq!(
            data.pointer("/oai_settings/proxy_password").is_some(),
            root == &phone
        );
    }
    for path in [
        "secrets.json",
        "backups/chat_old.jsonl",
        "OpenAI Settings/credential.json",
        "user/files/.tmp-pending.txt",
    ] {
        assert!(!desktop.join(path).exists())
    }
    for (s, root, body) in [(&x, &phone, "left"), (&y, &desktop, "right")] {
        s.activity(true, true).await.unwrap();
        for ((path, _), (_, data)) in docs("mobile").into_iter().zip(docs(body)) {
            fs::write(root.join(path), data).unwrap();
        }
    }
    x.activity(false, true).await.unwrap();
    y.activity(false, true).await.unwrap();
    assert_eq!(
        tokio::join!(idle(&x), idle(&y)),
        ("synced".into(), "synced".into())
    );
    for _ in 0..2 {
        for root in [&phone, &desktop] {
            for (path, _) in docs("mobile") {
                let dir = root.join(path).parent().unwrap().to_owned();
                let entries: Vec<_> = fs::read_dir(&dir)
                    .unwrap()
                    .map(|e| e.unwrap().path())
                    .filter(|p| {
                        !matches!(
                            p.file_name().unwrap().to_str(),
                            Some("credential.json" | ".tmp-pending.txt")
                        )
                    })
                    .collect();
                assert_eq!(entries.len(), 3, "{dir:?} {entries:?}");
                for body in ["left", "right"] {
                    let value = if dir.ends_with("characters") {
                        STANDARD.encode(json!({"name":body}).to_string())
                    } else {
                        body.to_owned()
                    };
                    let n = entries
                        .iter()
                        .filter(|p| {
                            fs::read(p)
                                .unwrap()
                                .windows(value.len())
                                .any(|b| b == value.as_bytes())
                        })
                        .count();
                    assert_eq!(n, 1, "{dir:?} {body} {entries:?}");
                }
            }
        }
        x.activity(true, true).await.unwrap();
        x.activity(false, true).await.unwrap();
        assert_eq!(idle(&x).await, "synced");
    }
    x.enable(false).await.unwrap();
    y.enable(false).await.unwrap();
    x.activity(true, true).await.unwrap();
    y.activity(true, true).await.unwrap();
    create(&phone, "manualA");
    create(&desktop, "manualB");
    x.activity(false, true).await.unwrap();
    y.activity(false, true).await.unwrap();
    assert_eq!(idle(&x).await, "off");
    assert_eq!(idle(&y).await, "off");
    assert!(
        !phone.join("worlds/manualB.json").exists()
            && !desktop.join("worlds/manualA.json").exists()
    );
    let status = x.merge_peer(bi.device_id.to_string()).await.unwrap();
    assert_eq!(status.state, "synced");
    assert!(!status.enabled);
    verify(&phone, "manualB");
    verify(&desktop, "manualA");
    assert!(!y.status().await.unwrap().enabled);
    sx.retire().await;
    sy.retire().await;
}
