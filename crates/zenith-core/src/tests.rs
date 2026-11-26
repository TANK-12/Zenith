//! Focused tests of the undo store, one behaviour each.

use crate::format::{self, Journal};
use crate::testkit::{digest, read_files, TempDir};
use crate::{Change, Error, Reason, Repair, StartCheck, Started, Store};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn store(dir: &TempDir) -> Store {
    Store::open(dir.path()).expect("open the store")
}

fn write_data(store: &Store, unit: &str, path: &str, bytes: &[u8]) {
    let file = store.data_dir(unit).unwrap().join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}

fn data(store: &Store, unit: &str) -> BTreeMap<String, Vec<u8>> {
    read_files(&store.data_dir(unit).unwrap())
}

fn map(list: &[(&str, &[u8])]) -> BTreeMap<String, Vec<u8>> {
    list.iter()
        .map(|(p, b)| (p.to_string(), b.to_vec()))
        .collect()
}

fn changes(store: &Store, unit: &str) -> Vec<Change> {
    store
        .events(unit)
        .unwrap()
        .into_iter()
        .map(|e| e.change)
        .collect()
}

#[cfg(unix)]
fn chmod(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Every path under `dir` with its size, readable or not.
#[cfg(unix)]
fn digest_unreadable_ok(dir: &Path) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(next) = todo.pop() {
        for entry in fs::read_dir(&next).unwrap() {
            let entry = entry.unwrap();
            let meta = fs::symlink_metadata(entry.path()).unwrap();
            if meta.is_dir() {
                todo.push(entry.path());
            }
            let rel = entry.path().strip_prefix(dir).unwrap().to_path_buf();
            out.insert(rel.to_string_lossy().into_owned(), meta.len());
        }
    }
    out
}

/// Whether any file under `dir` holds `needle`.
fn store_holds(dir: &Path, needle: &[u8]) -> bool {
    read_files(dir)
        .values()
        .any(|b| b.windows(needle.len()).any(|w| w == needle))
}

fn fail_versions(store: &mut Store, failing: &'static [u64]) {
    store.set_start_probe(move |_, version| {
        if failing.contains(&version) {
            Err("test says no".to_string())
        } else {
            Ok(())
        }
    });
}

#[test]
fn name_matches_the_folder() {
    assert_eq!(crate::NAME, "zenith-core");
}

#[test]
fn install_makes_version_one_with_empty_data() {
    let dir = TempDir::new("install");
    let s = store(&dir);
    let v = s
        .install("app", &[("app.bin", b"one"), ("lib/core.so", b"core")])
        .unwrap();
    assert_eq!(v, 1);
    assert_eq!(s.current("app").unwrap(), 1);
    let files = read_files(&s.version_files("app", 1).unwrap());
    assert_eq!(files, map(&[("app.bin", b"one"), ("lib/core.so", b"core")]));
    assert!(data(&s, "app").is_empty());
    assert_eq!(changes(&s, "app"), [Change::Installed { version: 1 }]);
    assert_eq!(s.units().unwrap(), ["app"]);
    let started = s.start("app").unwrap();
    assert_eq!(
        started,
        Started {
            version: 1,
            fell_back: vec![]
        }
    );
    assert!(matches!(
        s.install("app", &[]),
        Err(Error::AlreadyInstalled { .. })
    ));
}

#[test]
fn update_snapshots_data_and_flips_the_pointer() {
    let dir = TempDir::new("update");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    write_data(&s, "app", "settings.txt", b"blue");
    assert_eq!(s.update("app", &[("app.bin", b"two")]).unwrap(), 2);
    assert_eq!(s.current("app").unwrap(), 2);
    let snapshot = read_files(&dir.path().join("units/app/snapshots/2"));
    assert_eq!(snapshot, map(&[("settings.txt", b"blue")]));
    assert_eq!(
        read_files(&s.version_files("app", 1).unwrap()),
        map(&[("app.bin", b"one")])
    );
    assert_eq!(
        read_files(&s.version_files("app", 2).unwrap()),
        map(&[("app.bin", b"two")])
    );
    assert_eq!(
        data(&s, "app"),
        map(&[("settings.txt", b"blue")]),
        "update leaves live data alone"
    );
    assert!(matches!(
        s.update("ghost", &[]),
        Err(Error::NotInstalled { .. })
    ));
}

#[test]
fn rollback_is_one_move_and_restores_data() {
    let dir = TempDir::new("rollback");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    write_data(&s, "app", "settings.txt", b"blue");
    s.update("app", &[("app.bin", b"two")]).unwrap();
    write_data(&s, "app", "settings.txt", b"migrated by two");
    write_data(&s, "app", "new/cache.bin", b"two's cache");
    assert_eq!(s.rollback("app").unwrap(), 1);
    assert_eq!(s.current("app").unwrap(), 1);
    assert_eq!(data(&s, "app"), map(&[("settings.txt", b"blue")]));
    let last = changes(&s, "app").pop().unwrap();
    assert_eq!(
        last,
        Change::RolledBack {
            from: 2,
            to: 1,
            reason: Reason::Asked
        }
    );
    let leftovers: Vec<String> = fs::read_dir(dir.path().join("units/app"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains('.') || n == "journal")
        .collect();
    assert!(leftovers.is_empty(), "no spare folders left: {leftovers:?}");
}

#[test]
fn rollback_from_the_first_version_changes_nothing() {
    let dir = TempDir::new("rollback-first");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    write_data(&s, "app", "settings.txt", b"blue");
    let before = digest(dir.path());
    let refused = s.rollback("app");
    assert!(matches!(
        refused,
        Err(Error::NothingToRollBack { version: 1, .. })
    ));
    assert_eq!(digest(dir.path()), before);
}

#[test]
fn failed_start_falls_back_by_itself() {
    let dir = TempDir::new("failed-start");
    let mut s = store(&dir);
    fail_versions(&mut s, &[2, 3]);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    write_data(&s, "app", "settings.txt", b"one");
    s.update("app", &[("app.bin", b"two")]).unwrap();
    write_data(&s, "app", "settings.txt", b"two");
    s.update("app", &[("app.bin", b"three")]).unwrap();
    write_data(&s, "app", "settings.txt", b"three");
    let started = s.start("app").unwrap();
    assert_eq!(started.version, 1);
    let path: Vec<(u64, u64)> = started
        .fell_back
        .iter()
        .map(|f| (f.version, f.went_back_to))
        .collect();
    assert_eq!(path, [(3, 2), (2, 1)]);
    assert!(started.fell_back[0].why.contains("test says no"));
    assert_eq!(data(&s, "app"), map(&[("settings.txt", b"one")]));
    let tail: Vec<Change> = changes(&s, "app").split_off(3);
    assert_eq!(
        tail,
        [
            Change::RolledBack {
                from: 3,
                to: 2,
                reason: Reason::FailedStart
            },
            Change::RolledBack {
                from: 2,
                to: 1,
                reason: Reason::FailedStart
            },
        ]
    );
}

#[test]
fn a_damaged_file_fails_the_start_check() {
    let dir = TempDir::new("damaged");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    s.update("app", &[("app.bin", b"two"), ("lib/x.so", b"x")])
        .unwrap();
    assert_eq!(s.check("app", 2).unwrap(), StartCheck::Starts);
    fs::write(s.version_files("app", 2).unwrap().join("lib/x.so"), b"X").unwrap();
    assert_eq!(
        s.check("app", 2).unwrap(),
        StartCheck::Fails("its file lib/x.so is damaged".into())
    );
    fs::write(s.version_files("app", 2).unwrap().join("lib/x.so"), b"x").unwrap();
    fs::write(s.version_files("app", 2).unwrap().join("stray"), b"?").unwrap();
    assert_eq!(
        s.check("app", 2).unwrap(),
        StartCheck::Fails("its file stray is not in its manifest".into())
    );
    let started = s.start("app").unwrap();
    assert_eq!(started.version, 1);
}

#[test]
fn a_missing_marker_or_damaged_meta_still_falls_back_through_the_history() {
    let dir = TempDir::new("meta");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    s.update("app", &[("app.bin", b"two")]).unwrap();
    let vdir = dir.path().join("units/app/versions/2");
    fs::write(vdir.join("meta"), b"junk").unwrap();
    fs::remove_file(vdir.join("complete")).unwrap();
    assert_eq!(
        s.check("app", 2).unwrap(),
        StartCheck::Fails("its completeness marker is missing".into())
    );
    assert_eq!(s.start("app").unwrap().version, 1);
}

#[test]
fn when_no_version_starts_nothing_moves() {
    let dir = TempDir::new("none-starts");
    let mut s = store(&dir);
    fail_versions(&mut s, &[1]);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    let before = digest(dir.path());
    let failed = s.start("app");
    assert!(matches!(
        failed,
        Err(Error::NoVersionStarts { version: 1, .. })
    ));
    assert!(s.recover().is_err());
    assert_eq!(digest(dir.path()), before);
}

#[test]
fn history_lists_versions_with_what_happened() {
    let dir = TempDir::new("history");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    s.update("app", &[("app.bin", b"two")]).unwrap();
    s.rollback("app").unwrap();
    s.update("app", &[("app.bin", b"three")]).unwrap();
    let list = s.history("app").unwrap();
    let summary: Vec<(u64, Option<u64>, bool, bool, usize)> = list
        .iter()
        .map(|v| {
            (
                v.version,
                v.previous,
                v.current,
                v.has_snapshot,
                v.changes.len(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (1, None, false, false, 4),
            (2, Some(1), false, true, 2),
            (3, Some(1), true, true, 1)
        ]
    );
    assert!(list.iter().all(|v| v.intact));
    let seqs: Vec<u64> = s.events("app").unwrap().iter().map(|e| e.seq).collect();
    assert_eq!(seqs, [1, 2, 3, 4]);
}

#[test]
fn names_and_paths_are_checked() {
    let dir = TempDir::new("names");
    let s = store(&dir);
    for unit in [
        "",
        "../up",
        ".hidden",
        "a/b",
        "spaces here",
        &"x".repeat(65),
    ] {
        assert!(
            matches!(s.install(unit, &[]), Err(Error::BadName { .. })),
            "unit {unit:?}"
        );
    }
    let bad_files: [&[(&str, &[u8])]; 6] = [
        &[("", b"")],
        &[("/etc/passwd", b"")],
        &[("a/../b", b"")],
        &[("a//b", b"")],
        &[("a", b""), ("a", b"")],
        &[("lib", b""), ("lib/x.so", b"")],
    ];
    for files in bad_files {
        assert!(
            matches!(s.install("app", files), Err(Error::BadName { .. })),
            "files {files:?}"
        );
    }
    assert!(s.units().unwrap().is_empty());
    s.install("app-2_x.y", &[("read me.txt", b"spaces are fine")])
        .unwrap();
}

#[test]
fn an_interrupted_change_waits_for_recover() {
    let dir = TempDir::new("interrupted");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    write_data(&s, "app", "settings.txt", b"blue");
    s.crash_after(Some(8));
    assert!(s
        .update("app", &[("app.bin", b"two")])
        .unwrap_err()
        .is_crash());
    drop(s);
    let s = store(&dir);
    assert!(matches!(
        s.update("app", &[]),
        Err(Error::Interrupted { .. })
    ));
    assert!(matches!(s.rollback("app"), Err(Error::Interrupted { .. })));
    assert!(matches!(s.start("app"), Err(Error::Interrupted { .. })));
    let repairs = s.recover().unwrap();
    assert_eq!(
        repairs,
        [Repair::Undone {
            unit: "app".into(),
            change: Change::Updated { from: 1, to: 2 }
        }]
    );
    assert_eq!(s.current("app").unwrap(), 1);
    assert_eq!(data(&s, "app"), map(&[("settings.txt", b"blue")]));
    assert_eq!(s.update("app", &[("app.bin", b"two")]).unwrap(), 2);
}

#[test]
fn a_crashed_install_is_removed_or_finished() {
    let dir = TempDir::new("partial-install");
    let s = store(&dir);
    s.crash_after(Some(2));
    assert!(s
        .install("app", &[("app.bin", b"one")])
        .unwrap_err()
        .is_crash());
    drop(s);
    let s = store(&dir);
    assert!(matches!(
        s.install("app", &[]),
        Err(Error::Interrupted { .. })
    ));
    let repairs = s.recover().unwrap();
    assert_eq!(
        repairs,
        [Repair::RemovedPartialInstall { unit: "app".into() }]
    );
    assert!(!dir.path().join("units/app").exists());
    assert!(s.recover().unwrap().is_empty());
    assert_eq!(s.install("app", &[("app.bin", b"one")]).unwrap(), 1);
}

#[cfg(unix)]
#[test]
fn an_update_that_cannot_snapshot_undoes_itself() {
    let dir = TempDir::new("unreadable");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    let secret = s.data_dir("app").unwrap().join("secret.key");
    fs::write(&secret, b"key").unwrap();
    chmod(&secret, 0o000);
    let before = digest_unreadable_ok(dir.path());
    let failed = s.update("app", &[("app.bin", b"two")]);
    chmod(&secret, 0o600);
    assert!(matches!(failed, Err(Error::Io { .. })), "{failed:?}");
    assert_eq!(
        digest_unreadable_ok(dir.path()),
        before,
        "the failed update left nothing behind"
    );
    assert_eq!(s.current("app").unwrap(), 1);
}

#[cfg(unix)]
#[test]
fn symbolic_links_in_data_come_back_on_rollback() {
    let dir = TempDir::new("links");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    let data_dir = s.data_dir("app").unwrap();
    fs::write(data_dir.join("real.txt"), b"real").unwrap();
    std::os::unix::fs::symlink("real.txt", data_dir.join("link.txt")).unwrap();
    s.update("app", &[("app.bin", b"two")]).unwrap();
    fs::remove_file(data_dir.join("link.txt")).unwrap();
    s.rollback("app").unwrap();
    let target = fs::read_link(s.data_dir("app").unwrap().join("link.txt")).unwrap();
    assert_eq!(target, Path::new("real.txt"));
}

#[test]
fn recover_on_a_clean_store_does_nothing() {
    let dir = TempDir::new("clean");
    let s = store(&dir);
    assert!(s.recover().unwrap().is_empty());
    s.install("app", &[("app.bin", b"one")]).unwrap();
    s.update("app", &[("app.bin", b"two")]).unwrap();
    let before = digest(dir.path());
    assert!(s.recover().unwrap().is_empty());
    assert_eq!(digest(dir.path()), before);
}

#[test]
fn formats_read_back_and_refuse_damage() {
    let journal = Journal {
        event: 7,
        change: Change::RolledBack {
            from: 4,
            to: 2,
            reason: Reason::FailedStart,
        },
    };
    let bytes = journal.encode();
    assert_eq!(Journal::decode(&bytes), Some(journal));
    let mut damaged = bytes.clone();
    damaged[20] ^= 1;
    assert_eq!(Journal::decode(&damaged), None);
    assert_eq!(Journal::decode(&bytes[..bytes.len() - 3]), None);

    let events = vec![
        crate::Event {
            seq: 1,
            change: Change::Installed { version: 1 },
        },
        crate::Event {
            seq: 2,
            change: Change::Updated { from: 1, to: 2 },
        },
    ];
    assert_eq!(
        format::decode_history(&format::encode_history(&events)),
        Some(events)
    );
    assert_eq!(
        format::decode_history(b"zenith-history 0\n2 installed 1\n"),
        None
    );

    let entries = vec![format::Entry {
        path: "a b/c d.txt".into(),
        size: 3,
        hash: 0xabc,
    }];
    assert_eq!(
        format::decode_manifest(&format::encode_manifest(&entries)),
        Some(entries)
    );
    assert_eq!(format::decode_pointer(b"12\n"), Some(12));
    assert_eq!(format::decode_pointer(b"1"), None);
    assert_eq!(format::decode_pointer(b"0\n"), None);
}

#[test]
fn one_stuck_unit_does_not_stop_the_others() {
    let dir = TempDir::new("stuck");
    let s = store(&dir);
    s.install("a-stuck", &[("app.bin", b"one")]).unwrap();
    s.install("b-fine", &[("app.bin", b"one")]).unwrap();
    s.crash_after(Some(8));
    assert!(s
        .update("b-fine", &[("app.bin", b"two")])
        .unwrap_err()
        .is_crash());
    drop(s);
    let mut s = store(&dir);
    s.set_start_probe(|unit, _| match unit {
        "a-stuck" => Err("never starts".to_string()),
        _ => Ok(()),
    });
    let failed = s.recover();
    assert!(matches!(failed, Err(Error::NoVersionStarts { ref unit, .. }) if unit == "a-stuck"));
    assert_eq!(s.update("b-fine", &[("app.bin", b"two")]).unwrap(), 2);
}

#[test]
fn a_lost_pointer_is_repointed_and_nothing_is_cleaned_away() {
    let dir = TempDir::new("lost-pointer");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    s.update("app", &[("app.bin", b"two")]).unwrap();
    write_data(&s, "app", "settings.txt", b"precious");
    fs::remove_file(dir.path().join("units/app/current")).unwrap();
    let repairs = s.recover().unwrap();
    assert!(matches!(
        repairs.as_slice(),
        [Repair::Repointed { to: 2, .. }]
    ));
    assert_eq!(s.current("app").unwrap(), 2);
    let kept = read_files(&dir.path().join("units/app/data"));
    assert_eq!(kept, map(&[("settings.txt", b"precious")]));
    assert!(
        s.recover().unwrap().is_empty(),
        "a second recover does nothing"
    );
}

#[test]
fn a_damaged_pointer_names_the_newest_intact_version() {
    for (damage, label) in [
        (&b"garbage"[..], "garbage"),
        (&b"9\n"[..], "a version that is not there"),
        (&b""[..], "empty"),
    ] {
        let dir = TempDir::new("damaged-pointer");
        let s = store(&dir);
        s.install("app", &[("app.bin", b"one")]).unwrap();
        s.update("app", &[("app.bin", b"two")]).unwrap();
        s.update("app", &[("app.bin", b"three")]).unwrap();
        // the newest version is broken too, so the pointer goes to 2
        fs::write(
            dir.path().join("units/app/versions/3/files/app.bin"),
            b"thr3e",
        )
        .unwrap();
        fs::write(dir.path().join("units/app/current"), damage).unwrap();
        let repairs = s.recover().unwrap();
        assert!(
            matches!(repairs.as_slice(), [Repair::Repointed { to: 2, .. }]),
            "{label}: {repairs:?}"
        );
        assert_eq!(s.current("app").unwrap(), 2, "{label}");
        assert_eq!(
            read_files(&s.version_files("app", 2).unwrap()),
            map(&[("app.bin", b"two")])
        );
    }
}

#[test]
fn a_damaged_pointer_after_a_rollback_stays_rolled_back() {
    let dir = TempDir::new("pointer-after-rollback");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    s.update("app", &[("app.bin", b"two")]).unwrap();
    s.update("app", &[("app.bin", b"three")]).unwrap();
    assert_eq!(s.rollback("app").unwrap(), 2);
    fs::write(dir.path().join("units/app/current"), b"?").unwrap();
    let repairs = s.recover().unwrap();
    assert!(
        matches!(repairs.as_slice(), [Repair::Repointed { to: 2, .. }]),
        "{repairs:?}"
    );
}

#[test]
fn a_lost_pointer_never_goes_above_the_version_last_in_use() {
    let dir = TempDir::new("pointer-ceiling");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    s.update("app", &[("app.bin", b"two")]).unwrap();
    s.update("app", &[("app.bin", b"three")]).unwrap();
    assert_eq!(s.rollback("app").unwrap(), 2);
    fs::write(
        dir.path().join("units/app/versions/2/files/app.bin"),
        b"tw0",
    )
    .unwrap();
    fs::write(dir.path().join("units/app/current"), b"?").unwrap();
    let repairs = s.recover().unwrap();
    assert!(
        matches!(repairs.as_slice(), [Repair::Repointed { to: 1, .. }]),
        "version 3 was rolled back from, so 1 it is: {repairs:?}"
    );
}

#[test]
fn losing_pointer_and_history_keeps_a_unit_with_data_or_later_versions() {
    let dir = TempDir::new("pointer-and-history");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    s.update("app", &[("app.bin", b"two")]).unwrap();
    write_data(&s, "app", "keep.txt", b"precious");
    fs::remove_file(dir.path().join("units/app/history")).unwrap();
    fs::remove_file(dir.path().join("units/app/current")).unwrap();
    let repairs = s.recover().unwrap();
    assert!(
        matches!(repairs.as_slice(), [Repair::Repointed { to: 2, .. }]),
        "{repairs:?}"
    );
    assert_eq!(data(&s, "app"), map(&[("keep.txt", b"precious")]));
}

#[test]
fn a_damaged_pointer_with_no_intact_version_is_reported() {
    let dir = TempDir::new("no-intact");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    fs::write(
        dir.path().join("units/app/versions/1/files/app.bin"),
        b"0ne",
    )
    .unwrap();
    fs::write(dir.path().join("units/app/current"), b"x").unwrap();
    assert!(matches!(s.recover(), Err(Error::Damaged { .. })));
    assert_eq!(
        fs::read(dir.path().join("units/app/current")).unwrap(),
        b"x"
    );
}

#[test]
fn a_damaged_pointer_during_a_change_is_left_alone() {
    let dir = TempDir::new("pointer-journal");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    let journal = Journal {
        event: 2,
        change: Change::Updated { from: 1, to: 2 },
    };
    fs::write(dir.path().join("units/app/journal"), journal.encode()).unwrap();
    fs::write(dir.path().join("units/app/current"), b"x").unwrap();
    assert!(matches!(s.recover(), Err(Error::Damaged { .. })));
    assert_eq!(
        fs::read(dir.path().join("units/app/current")).unwrap(),
        b"x"
    );
}

#[test]
fn rollback_keeps_the_data_it_replaces_and_roll_forward_undoes_it() {
    let dir = TempDir::new("roll-forward");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    write_data(&s, "app", "notes.txt", b"one's notes");
    s.update("app", &[("app.bin", b"two")]).unwrap();
    write_data(&s, "app", "notes.txt", b"three weeks of notes under two");
    assert_eq!(s.rollback("app").unwrap(), 1);
    assert!(store_holds(dir.path(), b"three weeks of notes under two"));
    let two = &s.history("app").unwrap()[1];
    assert!(two.has_kept_data && !two.current, "{two:?}");
    write_data(
        &s,
        "app",
        "later.txt",
        b"written under one after the rollback",
    );
    assert_eq!(s.roll_forward("app").unwrap(), 2);
    assert_eq!(
        data(&s, "app"),
        map(&[("notes.txt", b"three weeks of notes under two")])
    );
    assert!(matches!(
        s.roll_forward("app"),
        Err(Error::NothingToRollForward { version: 2, .. })
    ));
    assert_eq!(s.rollback("app").unwrap(), 1);
    assert_eq!(
        data(&s, "app"),
        map(&[
            ("later.txt", b"written under one after the rollback"),
            ("notes.txt", b"one's notes")
        ]),
        "rolling back again brings back the data from before the roll forward"
    );
    assert_eq!(
        changes(&s, "app")[2..],
        [
            Change::RolledBack {
                from: 2,
                to: 1,
                reason: Reason::Asked
            },
            Change::RolledForward { from: 1, to: 2 },
            Change::RolledBack {
                from: 2,
                to: 1,
                reason: Reason::Asked
            },
        ]
    );
    assert!(s.recover().unwrap().is_empty());
}

#[test]
fn a_failed_start_keeps_the_data_for_roll_forward() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let dir = TempDir::new("failed-start-kept");
    let mut s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    s.update("app", &[("app.bin", b"two")]).unwrap();
    write_data(&s, "app", "notes.txt", b"work done under two");
    let first = Arc::new(AtomicBool::new(true));
    let probe_first = Arc::clone(&first);
    s.set_start_probe(
        move |_, _| match probe_first.swap(false, Ordering::SeqCst) {
            true => Err("port busy for a moment".to_string()),
            false => Ok(()),
        },
    );
    assert_eq!(s.start("app").unwrap().version, 1);
    assert_eq!(data(&s, "app"), BTreeMap::new());
    assert_eq!(s.roll_forward("app").unwrap(), 2);
    assert_eq!(s.start("app").unwrap().fell_back, []);
    assert_eq!(
        data(&s, "app"),
        map(&[("notes.txt", b"work done under two")])
    );
}

#[cfg(unix)]
#[test]
fn read_only_folders_in_data_do_not_wedge_the_unit() {
    let dir = TempDir::new("read-only");
    let s = store(&dir);
    let open_all = |root: &Path| {
        let mut todo = vec![root.to_path_buf()];
        while let Some(next) = todo.pop() {
            chmod(&next, 0o755);
            for entry in fs::read_dir(&next).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_dir() {
                    todo.push(entry.path());
                }
            }
        }
    };
    s.install("app", &[("app.bin", b"one")]).unwrap();
    s.update("app", &[("app.bin", b"two")]).unwrap();
    write_data(&s, "app", "cache/x", b"two's cache");
    chmod(&s.data_dir("app").unwrap().join("cache"), 0o555);
    let back = s.rollback("app");
    write_data(&s, "app", "cache/y", b"one's cache");
    chmod(&s.data_dir("app").unwrap().join("cache"), 0o555);
    let results = [
        back,
        s.roll_forward("app"),
        s.rollback("app"),
        // This roll forward replaces snapshots/2, which holds the read-only
        // folder moved there by the first one.
        s.roll_forward("app"),
        s.update("app", &[("app.bin", b"three")]),
    ];
    let recovered = s.recover();
    open_all(dir.path());
    let got: Vec<u64> = results.into_iter().map(|r| r.unwrap()).collect();
    assert_eq!(got, [1, 2, 1, 2, 3]);
    assert!(recovered.unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn sockets_in_data_are_skipped_by_snapshots() {
    let dir = TempDir::new("socket");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    write_data(&s, "app", "settings.txt", b"blue");
    let socket = s.data_dir("app").unwrap().join("live.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    assert_eq!(s.update("app", &[("app.bin", b"two")]).unwrap(), 2);
    let snapshot = dir.path().join("units/app/snapshots/2");
    assert_eq!(read_files(&snapshot), map(&[("settings.txt", b"blue")]));
    assert!(!snapshot.join("live.sock").exists());
    assert_eq!(s.rollback("app").unwrap(), 1);
    assert_eq!(data(&s, "app"), map(&[("settings.txt", b"blue")]));
}

#[test]
fn changes_hold_the_store_lock() {
    use std::sync::{Arc, Mutex};
    let dir = TempDir::new("lock");
    let mut s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    let lock = dir.path().join("lock");
    let held = Arc::new(Mutex::new(None));
    let (probe_lock, probe_held) = (lock.clone(), Arc::clone(&held));
    s.set_start_probe(move |_, _| {
        let other = fs::File::open(&probe_lock).unwrap();
        let busy = matches!(other.try_lock(), Err(fs::TryLockError::WouldBlock));
        *probe_held.lock().unwrap() = Some(busy);
        Ok(())
    });
    s.start("app").unwrap();
    assert_eq!(
        *held.lock().unwrap(),
        Some(true),
        "start ran without the lock"
    );
    fs::File::open(&lock).unwrap().try_lock().unwrap();
}

#[test]
fn two_stores_on_one_folder_take_turns() {
    for round in 0..8 {
        let dir = TempDir::new("two-writers");
        store(&dir).install("app", &[("a", b"1")]).unwrap();
        std::thread::scope(|scope| {
            for t in 0..2u8 {
                let root = dir.path();
                scope.spawn(move || {
                    let s = Store::open(root).unwrap();
                    for i in 0..15u8 {
                        s.update("app", &[("a", &[t, i])]).unwrap();
                        s.rollback("app").unwrap();
                    }
                });
            }
        });
        let s = store(&dir);
        assert!(s.recover().unwrap().is_empty(), "round {round}");
        let history = s.history("app").unwrap();
        assert_eq!(
            history.len(),
            31,
            "round {round}: every update made a version"
        );
        assert!(history.iter().all(|v| v.intact), "round {round}");
        assert_eq!(s.current("app").unwrap(), 1, "round {round}");
    }
}

#[test]
fn a_damaged_history_is_reported_by_recover() {
    let dir = TempDir::new("damaged-history");
    let s = store(&dir);
    s.install("app", &[("app.bin", b"one")]).unwrap();
    fs::write(dir.path().join("units/app/history"), b"not a history\n").unwrap();
    assert!(matches!(s.recover(), Err(Error::Damaged { .. })));
}

#[test]
fn a_roll_forward_line_reads_back() {
    let journal = Journal {
        event: 3,
        change: Change::RolledForward { from: 1, to: 2 },
    };
    assert_eq!(Journal::decode(&journal.encode()), Some(journal));
}

#[test]
fn a_lock_wait_gives_up_with_busy_and_changes_nothing() {
    let dir = TempDir::new("lock-wait");
    let mut s = store(&dir);
    s.install("app", &[("a.txt", b"1")]).unwrap();
    let holder = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.path().join("lock"))
        .unwrap();
    holder.lock().unwrap();
    s.set_lock_wait(Some(std::time::Duration::from_millis(60)));
    let err = s.update("app", &[("a.txt", b"2")]).unwrap_err();
    assert!(
        matches!(err, Error::Busy { waited_ms } if waited_ms >= 60),
        "{err}"
    );
    assert_eq!(s.current("app").unwrap(), 1);
    holder.unlock().unwrap();
    assert_eq!(s.update("app", &[("a.txt", b"2")]).unwrap(), 2);
}

#[test]
fn a_store_can_move_to_another_thread() {
    fn is_send<T: Send>(_: &T) {}
    let dir = TempDir::new("send");
    let mut s = store(&dir);
    s.set_start_probe(|_, _| Ok(()));
    is_send(&s);
}
