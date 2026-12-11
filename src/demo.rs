//! Sample data used to take screenshots (`cargo run --features demo`).
//! Set `SWITCHDROP_DEMO=1` for the connected view or `SWITCHDROP_DEMO=welcome`.

use crate::{mtp::ObjectInfo, mtp::StorageInfo, App, QItem, Status};
use std::path::PathBuf;

const GB: u64 = 1024 * 1024 * 1024;

pub fn fill(app: &mut App) {
    let Ok(mode) = std::env::var("SWITCHDROP_DEMO") else {
        return;
    };
    app.devices = vec!["DBI  [057e:201d]".into()];
    if mode == "welcome" {
        return;
    }
    app.connected = true;
    app.model = "DBI 849".into();
    let st = |id, name: &str, free, max| StorageInfo {
        id,
        description: name.into(),
        label: String::new(),
        max,
        free,
    };
    app.storages = vec![
        st(1, "SD Card install", 182 * GB, 238 * GB),
        st(2, "NAND install", 19 * GB, 26 * GB),
        st(3, "SD Card", 182 * GB, 238 * GB),
    ];
    app.sel_storage = 2;
    app.path = vec![(10, "games".into())];
    let o = |h, name: &str, dir, size| ObjectInfo {
        handle: h,
        name: name.into(),
        is_dir: dir,
        size,
    };
    app.entries = vec![
        o(11, "backups", true, 0),
        o(12, "homebrew", true, 0),
        o(
            13,
            "Star Racer Deluxe [0100A1B2C3D40000].nsp",
            false,
            3_480_000_000,
        ),
        o(14, "Pixel Quest Update v1.2.nsp", false, 412_000_000),
        o(15, "readme.txt", false, 2_300),
    ];
    let q = |name: &str, size: u64, done: u64, status: Status| QItem {
        local: PathBuf::from(name),
        size,
        done,
        status,
        storage: 3,
        parent: 10,
        dirs: vec![],
        dest: "SD Card / games".into(),
    };
    app.queue = vec![
        q(
            "Ocean Tales [01007F3E2A9B0000].nsz",
            6 * GB,
            6 * GB,
            Status::Done,
        ),
        q(
            "Mountain Run Complete Edition.xci",
            14 * GB,
            6 * GB + GB / 2,
            Status::Running,
        ),
        q(
            "Mountain Run DLC Pack.nsp",
            900 * 1024 * 1024,
            0,
            Status::Pending,
        ),
        q(
            "Huge Archive.zip",
            300 * GB,
            0,
            Status::Failed("SendObjectInfo: 0x200C (storage full)".into()),
        ),
    ];
    app.uploading = true;
}
