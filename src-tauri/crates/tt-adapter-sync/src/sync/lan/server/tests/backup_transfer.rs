use super::*;
use crate::sync::lan::{archive_files, peer_discovery::LanPeerDiscovery};
use std::{fs, path::Path};
use tt_adapter_storage_core::repositories::FileChatRepository;
use tt_contracts::{
    continuity::{ArchiveAction, ContinuityStatus},
    host::HostPlatform,
    lan_discovery::LanDiscoveredDevice,
};
use tt_ports::{
    continuity::{ContinuityEvents, ContinuityService},
    lan_discovery::LanDiscoveryHost,
    repositories::chat_repository::ChatRepository,
};

struct Quiet;
#[async_trait]
impl LanDiscoveryHost for Quiet {
    async fn set_enabled(&self, _: bool) -> Result<(), DomainError> {
        Ok(())
    }
    fn publish_changed(&self, _: Vec<LanDiscoveredDevice>) {}
}
#[async_trait]
impl ContinuityEvents for Quiet {
    fn status(&self, _: ContinuityStatus) {}
    async fn changed(&self, _: Vec<String>) -> Result<(), DomainError> {
        Ok(())
    }
}
pub(super) fn service(
    user: &Path,
    store: &LanPeerStore,
) -> (Arc<Continuity>, Arc<FileChatRepository>) {
    let repo = Arc::new(FileChatRepository::new(
        user.join("characters"),
        user.join("chats"),
        user.join("group chats"),
        user.join("backups"),
    ));
    let svc = Continuity::new(
        user.to_owned(),
        store.clone(),
        LanPeerDiscovery::new(Arc::new(Quiet)).without_multicast(),
        TEST_USER_AGENT.into(),
        Arc::new(tokio::sync::Semaphore::new(1)),
        Arc::new(Quiet),
        repo.clone(),
        crate::sync::lan::continuity::preferences::test_repo(user),
        Arc::new(tokio::sync::Mutex::new(())),
    );
    (Arc::new(svc), repo)
}
pub(super) async fn pair(store: &LanPeerStore, peer: &LanSyncIdentity, port: u16, pin: &str) {
    let public_key = URL_SAFE_NO_PAD
        .decode(ttsync_core::crypto::device_pubkey_b64url(&peer.ed25519_seed).unwrap())
        .unwrap();
    store
        .upsert_paired_device(LanSyncPairedDevice {
            platform: Some(peer.platform.clone()),
            grant: PeerGrant {
                device_id: peer.device_id.clone(),
                device_name: peer.device_name.clone(),
                public_key,
                permissions: Permissions {
                    read: true,
                    write: false,
                    mirror_delete: false,
                },
                paired_at_ms: now_ms(),
                last_sync_ms: None,
            },
            base_url: format!("https://127.0.0.1:{port}"),
            spki_sha256: pin.into(),
        })
        .await
        .unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn backup_transfer_uses_pinned_session_and_durable_receipts() {
    let temp = tempfile::tempdir().unwrap();
    let mobile = temp.path().join("mobile/default-user");
    let desktop = temp.path().join("desktop/default-user");
    let a = LanPeerStore::new(mobile.clone(), HostPlatform::Ios);
    let b = LanPeerStore::new(desktop.clone(), HostPlatform::Windows);
    let phone = a.load_or_create_identity().await.unwrap();
    let pc = b.load_or_create_identity().await.unwrap();
    let (receiver, _) = service(&desktop, &b);
    let (sender, repo) = service(&mobile, &a);
    let mut server = spawn_with_continuity(
        "127.0.0.1:0".parse().unwrap(),
        temp.path().join("desktop"),
        b.clone(),
        noop_inbound(),
        recording_events(),
        crate::sync::workspace::empty_database_access(),
        Some(receiver.clone()),
    )
    .await
    .unwrap();
    pair(&a, &pc, server.addr.port(), &server.spki_sha256).await;
    pair(&b, &phone, 59999, "unused-return-address").await;
    let src = mobile.join("chats/Story/session.jsonl");
    fs::create_dir_all(src.parent().unwrap()).unwrap();
    fs::create_dir_all(mobile.join("backups")).unwrap();
    fs::create_dir_all(desktop.join("backups")).unwrap();
    let data = b"{\"chat_metadata\":{\"integrity\":\"s\"}}\n{\"mes\":\"original\"}";
    fs::write(&src, data).unwrap();
    fs::write(src.with_file_name("branch.jsonl"), data).unwrap();
    let local = desktop.join("backups/chat_local_20261227-010101.jsonl");
    fs::write(&local, data).unwrap();
    use tt_ports::settings::ChatBackupRuntime;
    repo.reconcile_chat_backups().await.unwrap();
    repo.backup_chat_automatic("Story", "session")
        .await
        .unwrap();
    let names = archive_files::list(&mobile).unwrap();
    assert_eq!(names.len(), 1);
    let file = mobile.join("backups").join(&names[0]);
    let bytes = fs::read(&file).unwrap();
    let copy = || sender.backup_archive(pc.device_id.to_string(), ArchiveAction::Copy);
    let transfer = || sender.backup_archive(pc.device_id.to_string(), ArchiveAction::Transfer);
    let result = copy().await.unwrap();
    assert_eq!(result.issue, Some("denied"));
    assert!(file.is_file());
    let permit = |action| receiver.backup_archive(phone.device_id.to_string(), action);
    assert!(permit(ArchiveAction::Allow).await.unwrap().allowed);
    let (reopened, _) = service(&desktop, &b);
    assert!(
        reopened
            .backup_archive(phone.device_id.to_string(), ArchiveAction::Status)
            .await
            .unwrap()
            .allowed
    );
    assert!(permit(ArchiveAction::Copy).await.is_err());
    assert!(permit(ArchiveAction::Transfer).await.is_err());
    let copied = copy().await.unwrap();
    assert_eq!(
        (
            copied.transferred,
            copied.reused,
            copied.retained,
            copied.freed_bytes
        ),
        (1, 0, 1, 0)
    );
    assert_eq!(fs::read(&file).unwrap(), bytes);
    assert_eq!(repo.list_chat_backup_catalog().await.unwrap().len(), 1);
    let repeated = copy().await.unwrap();
    assert_eq!(
        (
            repeated.transferred,
            repeated.reused,
            repeated.retained,
            repeated.freed_bytes
        ),
        (0, 1, 1, 0)
    );
    assert_eq!(fs::read(&file).unwrap(), bytes);
    let report = transfer().await.unwrap();
    assert_eq!(
        (
            report.transferred,
            report.reused,
            report.retained,
            report.freed_bytes
        ),
        (0, 1, 0, bytes.len() as u64)
    );
    assert!(!file.exists());
    assert!(repo.list_chat_backup_catalog().await.unwrap().is_empty());
    let dest = fs::read_dir(desktop.join("chat-backup-archive"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join(&names[0]);
    assert_eq!(fs::read(&dest).unwrap(), bytes);
    // Simulate the sender still holding the file after losing the last reply.
    fs::write(&file, &bytes).unwrap();
    let retry = transfer().await.unwrap();
    assert_eq!((retry.reused, retry.transferred, retry.retained), (1, 0, 0));
    assert!(!file.exists());
    fs::write(&file, &bytes).unwrap();
    fs::write(&dest, b"different").unwrap();
    let other = mobile.join("backups/chat_second_20261227-010202.jsonl");
    fs::write(&other, data).unwrap();
    let invalid = mobile.join("backups/chat_broken_20261227-010203.jsonl");
    fs::write(&invalid, b"broken").unwrap();
    let conflict = transfer().await.unwrap();
    assert_eq!(
        (conflict.conflicts, conflict.retained, conflict.transferred),
        (1, 2, 1)
    );
    assert!(!other.exists());
    assert_eq!(
        fs::read(dest.with_file_name(other.file_name().unwrap())).unwrap(),
        data
    );
    assert_eq!(fs::read(&invalid).unwrap(), b"broken");
    assert_eq!(fs::read(&dest).unwrap(), b"different");
    assert_eq!(fs::read(&file).unwrap(), bytes);
    assert!(!permit(ArchiveAction::Revoke).await.unwrap().allowed);
    assert_eq!(transfer().await.unwrap().issue, Some("denied"));
    assert!(permit(ArchiveAction::Allow).await.unwrap().allowed);
    pair(&b, &phone, 59999, "paired-again").await;
    assert!(!permit(ArchiveAction::Status).await.unwrap().allowed);
    server.retire().await;
    assert!(transfer().await.is_err());
    assert_eq!(fs::read(&file).unwrap(), bytes);
    assert_eq!(fs::read(&src).unwrap(), data);
    assert_eq!(fs::read(src.with_file_name("branch.jsonl")).unwrap(), data);
    assert_eq!(fs::read(local).unwrap(), data);
    fs::write(
        &src,
        b"{\"chat_metadata\":{\"integrity\":\"s\"}}\n{\"mes\":\"later reply\"}",
    )
    .unwrap();
    repo.backup_chat_automatic("Story", "session")
        .await
        .unwrap();
    assert_eq!(archive_files::list(&mobile).unwrap().len(), 3);
}
