use wuji30_rust::journal::{redact, JournalEntry, JsonlJournal, SlotReceipt, SLOT_COUNT};

#[test]
fn redaction_removes_urls_and_sensitive_values() {
    let text = redact(
        "点击任务 https://example.invalid/path token=abc123 api_key: xyz password=secret 验证码=2468",
    );
    assert!(!text.contains("https://"));
    assert!(!text.contains("abc123"));
    assert!(!text.contains("xyz"));
    assert!(!text.contains("secret"));
    assert!(!text.contains("2468"));
    assert!(!text.contains("验证码"));
}

#[test]
fn jsonl_round_trip_keeps_slot_result_and_stop_reason() {
    let root = std::env::temp_dir().join(format!("wuji-journal-{}", std::process::id()));
    let path = root.join("run.jsonl");
    let journal = JsonlJournal::new(&path);
    let receipt = SlotReceipt::new(2, "捉鬼", "未核实", Some("画面未推进"))
        .expect("slot 2 is a valid zero-based slot");
    journal.append_receipt(&receipt).expect("append receipt");
    let entries = journal.read().expect("read journal");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].slot, Some(2));
    assert_eq!(entries[0].action, "捉鬼");
    assert_eq!(entries[0].result, "未核实");
    assert_eq!(entries[0].stop_reason.as_deref(), Some("画面未推进"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn append_sanitizes_entries_created_without_constructor() {
    let path = std::env::temp_dir().join(format!("wuji-journal-{}.jsonl", std::process::id()));
    let journal = JsonlJournal::new(&path);
    let entry = JournalEntry {
        timestamp_ms: 1,
        action: "password=hunter2".into(),
        slot: Some(0),
        result: "验证码=9999".into(),
        stop_reason: Some("https://secret.invalid".into()),
    };
    journal.append(&entry).expect("append sanitized entry");
    let raw = std::fs::read_to_string(&path).expect("read raw jsonl");
    assert!(!raw.contains("hunter2"));
    assert!(!raw.contains("9999"));
    assert!(!raw.contains("https://"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn invalid_slot_is_rejected() {
    let _entry = JournalEntry::new("任务", None, "完成", None);
    assert!(SlotReceipt::new(SLOT_COUNT, "任务", "完成", None).is_err());
}
