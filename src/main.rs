//! SwitchDrop — connect to the Nintendo Switch's MTP responder over a USB cable
//! and send files or folders to it with drag and drop.

#[cfg(feature = "demo")]
mod demo;
mod mtp;
mod theme;

use eframe::egui::{self, Align, Layout, RichText, Sense, Stroke, Vec2};
use mtp::{Mtp, ObjectInfo, StorageInfo, ROOT};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
};
use theme::*;

const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

// ───────────────────────────── UI ⇄ worker messages ─────────────────────────────

#[derive(Clone)]
struct Job {
    idx: usize,
    local: PathBuf,
    storage: u32,
    parent: u32,
    /// Sub-folders to create inside `parent` (when a folder is dropped).
    dirs: Vec<String>,
}

enum Cmd {
    Scan { all: bool },
    Connect { idx: usize, admin: bool },
    Disconnect,
    RefreshStorages,
    List { storage: u32, parent: u32 },
    Upload(Vec<Job>),
}

#[derive(Clone, PartialEq)]
enum Status {
    Pending,
    Running,
    Done,
    Failed(String),
}

enum Ev {
    Devices(Vec<String>),
    Connected {
        model: String,
        storages: Vec<StorageInfo>,
    },
    Disconnected,
    Storages(Vec<StorageInfo>),
    Listing {
        storage: u32,
        parent: u32,
        entries: Vec<ObjectInfo>,
    },
    Progress {
        idx: usize,
        done: u64,
    },
    State {
        idx: usize,
        status: Status,
    },
    UploadFinished,
    Error(String),
    Busy(bool),
}

// ───────────────────────────── Worker (USB thread) ─────────────────────────────

fn worker(rx: Receiver<Cmd>, tx: Sender<Ev>, ctx: egui::Context) {
    let send = |e: Ev| {
        let _ = tx.send(e);
        ctx.request_repaint();
    };
    let mut candidates: Vec<mtp::Candidate> = Vec::new();
    let mut dev: Option<Mtp> = None;

    while let Ok(cmd) = rx.recv() {
        send(Ev::Busy(true));
        match cmd {
            Cmd::Scan { all } => match mtp::find_devices(all) {
                Ok(c) => {
                    send(Ev::Devices(c.iter().map(|c| c.label.clone()).collect()));
                    candidates = c;
                }
                Err(e) => send(Ev::Error(e)),
            },
            Cmd::Connect { idx, admin } => {
                if let Some(mut d) = dev.take() {
                    d.close();
                }
                let Some(c) = candidates.get(idx) else {
                    send(Ev::Error("Invalid device, press Rescan.".into()));
                    send(Ev::Busy(false));
                    continue;
                };
                match Mtp::open(&c.info, admin).and_then(|mut d| d.storages().map(|s| (d, s))) {
                    Ok((d, storages)) => {
                        let model = if d.model.is_empty() {
                            c.label.clone()
                        } else {
                            d.model.clone()
                        };
                        dev = Some(d);
                        send(Ev::Connected { model, storages });
                    }
                    Err(e) => send(Ev::Error(e)),
                }
            }
            Cmd::Disconnect => {
                if let Some(mut d) = dev.take() {
                    d.close();
                }
                send(Ev::Disconnected);
            }
            Cmd::RefreshStorages => {
                if let Some(d) = dev.as_mut() {
                    match d.storages() {
                        Ok(s) => send(Ev::Storages(s)),
                        Err(e) => send(Ev::Error(e)),
                    }
                }
            }
            Cmd::List { storage, parent } => {
                if let Some(d) = dev.as_mut() {
                    match d.list(storage, parent) {
                        Ok(entries) => send(Ev::Listing {
                            storage,
                            parent,
                            entries,
                        }),
                        Err(e) => send(Ev::Error(format!("Could not list the folder: {e}"))),
                    }
                }
            }
            Cmd::Upload(jobs) => {
                let Some(d) = dev.as_mut() else {
                    for j in jobs {
                        send(Ev::State {
                            idx: j.idx,
                            status: Status::Failed("Not connected".into()),
                        });
                    }
                    send(Ev::UploadFinished);
                    send(Ev::Busy(false));
                    continue;
                };
                // Cache of folder listings made during this upload
                let mut listings: HashMap<(u32, u32), Vec<ObjectInfo>> = HashMap::new();
                for job in jobs {
                    send(Ev::State {
                        idx: job.idx,
                        status: Status::Running,
                    });
                    let res = upload_job(d, &job, &mut listings, &mut |done| {
                        send(Ev::Progress { idx: job.idx, done })
                    });
                    send(Ev::State {
                        idx: job.idx,
                        status: match res {
                            Ok(()) => Status::Done,
                            Err(e) => Status::Failed(e),
                        },
                    });
                }
                send(Ev::UploadFinished);
            }
        }
        send(Ev::Busy(false));
    }
}

fn listing<'a>(
    d: &mut Mtp,
    cache: &'a mut HashMap<(u32, u32), Vec<ObjectInfo>>,
    storage: u32,
    parent: u32,
) -> &'a mut Vec<ObjectInfo> {
    cache
        .entry((storage, parent))
        .or_insert_with(|| d.list(storage, parent).unwrap_or_default())
}

fn upload_job(
    d: &mut Mtp,
    job: &Job,
    cache: &mut HashMap<(u32, u32), Vec<ObjectInfo>>,
    progress: &mut dyn FnMut(u64),
) -> Result<(), String> {
    // 1) Make sure the sub-folders exist
    let mut parent = job.parent;
    for dir in &job.dirs {
        let existing = listing(d, cache, job.storage, parent)
            .iter()
            .find(|o| o.is_dir && o.name == *dir)
            .map(|o| o.handle);
        parent = match existing {
            Some(h) => h,
            None => {
                let h = d.mkdir(job.storage, parent, dir)?;
                listing(d, cache, job.storage, parent).push(ObjectInfo {
                    handle: h,
                    name: dir.clone(),
                    is_dir: true,
                    size: 0,
                });
                cache.insert((job.storage, h), Vec::new());
                h
            }
        };
    }

    // 2) If a file with the same name already exists, replace it
    let name = job
        .local
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let list = listing(d, cache, job.storage, parent);
    if let Some(pos) = list.iter().position(|o| !o.is_dir && o.name == name) {
        let h = list[pos].handle;
        list.remove(pos);
        d.delete(h)?;
    }

    // 3) Send it
    d.upload(job.storage, parent, &job.local, progress)
}

// ───────────────────────────── App state ─────────────────────────────

struct QItem {
    local: PathBuf,
    size: u64,
    done: u64,
    status: Status,
    storage: u32,
    parent: u32,
    dirs: Vec<String>,
    dest: String,
}

struct App {
    tx: Sender<Cmd>,
    rx: Receiver<Ev>,
    busy: bool,
    error: String,
    logo: egui::TextureHandle,

    devices: Vec<String>,
    sel_dev: usize,
    show_all: bool,

    connected: bool,
    model: String,
    storages: Vec<StorageInfo>,
    sel_storage: usize,
    path: Vec<(u32, String)>,
    entries: Vec<ObjectInfo>,
    loading: bool,

    queue: Vec<QItem>,
    uploading: bool,
    auto_send: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);

        let icon = eframe::icon_data::from_png_bytes(ICON_PNG).expect("embedded icon");
        let img = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        let logo = cc
            .egui_ctx
            .load_texture("logo", img, egui::TextureOptions::LINEAR);

        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        thread::spawn(move || worker(cmd_rx, ev_tx, ctx));
        if !cfg!(feature = "demo") {
            let _ = cmd_tx.send(Cmd::Scan { all: false });
        }

        #[allow(unused_mut)]
        let mut app = Self {
            tx: cmd_tx,
            rx: ev_rx,
            busy: false,
            error: String::new(),
            logo,
            devices: vec![],
            sel_dev: 0,
            show_all: false,
            connected: false,
            model: String::new(),
            storages: vec![],
            sel_storage: 0,
            path: vec![],
            entries: vec![],
            loading: false,
            queue: vec![],
            uploading: false,
            auto_send: true,
        };
        #[cfg(feature = "demo")]
        demo::fill(&mut app);
        app
    }

    fn cmd(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    fn storage_id(&self) -> Option<u32> {
        self.storages.get(self.sel_storage).map(|s| s.id)
    }

    fn current_parent(&self) -> u32 {
        self.path.last().map(|p| p.0).unwrap_or(ROOT)
    }

    fn current_label(&self) -> String {
        let mut s = self
            .storages
            .get(self.sel_storage)
            .map(|s| s.name())
            .unwrap_or_default();
        for (_, n) in &self.path {
            s.push_str(" / ");
            s.push_str(n);
        }
        s
    }

    fn reload(&mut self) {
        if let Some(st) = self.storage_id() {
            self.entries.clear();
            self.loading = true;
            self.cmd(Cmd::List {
                storage: st,
                parent: self.current_parent(),
            });
        }
    }

    fn add_dropped(&mut self, p: &Path) {
        let Some(storage) = self.storage_id() else {
            return;
        };
        let parent = self.current_parent();
        let dest = self.current_label();
        let mut files = Vec::new();
        collect(p, &[], &mut files);
        for (local, dirs, size) in files {
            let mut d = dest.clone();
            for x in &dirs {
                d.push_str(" / ");
                d.push_str(x);
            }
            self.queue.push(QItem {
                local,
                size,
                done: 0,
                status: Status::Pending,
                storage,
                parent,
                dirs,
                dest: d,
            });
        }
    }

    fn start(&mut self) {
        if self.uploading || !self.connected {
            return;
        }
        let jobs: Vec<Job> = self
            .queue
            .iter()
            .enumerate()
            .filter(|(_, q)| matches!(q.status, Status::Pending | Status::Failed(_)))
            .map(|(idx, q)| Job {
                idx,
                local: q.local.clone(),
                storage: q.storage,
                parent: q.parent,
                dirs: q.dirs.clone(),
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        for j in &jobs {
            self.queue[j.idx].status = Status::Pending;
            self.queue[j.idx].done = 0;
        }
        self.uploading = true;
        self.cmd(Cmd::Upload(jobs));
    }

    fn handle_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Ev::Busy(b) => self.busy = b,
                Ev::Error(e) => {
                    self.error = e;
                    self.loading = false;
                }
                Ev::Devices(d) => {
                    self.devices = d;
                    self.sel_dev = 0;
                    self.error.clear();
                }
                Ev::Connected { model, storages } => {
                    self.connected = true;
                    self.model = model;
                    self.storages = storages;
                    self.sel_storage = 0;
                    self.path.clear();
                    self.error.clear();
                    self.reload();
                }
                Ev::Disconnected => {
                    self.connected = false;
                    self.storages.clear();
                    self.entries.clear();
                    self.path.clear();
                }
                Ev::Storages(s) => self.storages = s,
                Ev::Listing {
                    storage,
                    parent,
                    entries,
                } => {
                    if Some(storage) == self.storage_id() && parent == self.current_parent() {
                        self.entries = entries;
                        self.loading = false;
                    }
                }
                Ev::Progress { idx, done } => {
                    if let Some(q) = self.queue.get_mut(idx) {
                        q.done = done.min(q.size);
                    }
                }
                Ev::State { idx, status } => {
                    if let Some(q) = self.queue.get_mut(idx) {
                        if status == Status::Done {
                            q.done = q.size;
                        }
                        q.status = status;
                    }
                }
                Ev::UploadFinished => {
                    self.uploading = false;
                    self.cmd(Cmd::RefreshStorages);
                    self.reload();
                    if self.auto_send && self.queue.iter().any(|q| q.status == Status::Pending) {
                        self.start();
                    }
                }
            }
        }
    }
}

/// Expands a dropped path into files (with their relative sub-folders).
fn collect(p: &Path, dirs: &[String], out: &mut Vec<(PathBuf, Vec<String>, u64)>) {
    let Some(name) = p.file_name().map(|n| n.to_string_lossy().to_string()) else {
        return;
    };
    if name.starts_with('.') {
        return; // .DS_Store and friends
    }
    if p.is_dir() {
        let mut sub = dirs.to_vec();
        sub.push(name);
        let Ok(rd) = fs::read_dir(p) else { return };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for e in entries {
            collect(&e, &sub, out);
        }
    } else if let Ok(m) = fs::metadata(p) {
        out.push((p.to_path_buf(), dirs.to_vec(), m.len()));
    }
}

fn human(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

// ───────────────────────────── Views ─────────────────────────────

impl App {
    fn header(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::none()
                    .fill(SURFACE)
                    .inner_margin(egui::Margin::symmetric(20.0, 14.0)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new(&self.logo).fit_to_exact_size(Vec2::splat(34.0)));
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("SwitchDrop")
                                .size(18.0)
                                .family(bold())
                                .color(TEXT),
                        );
                        ui.label(
                            RichText::new("MTP file transfer for Nintendo Switch")
                                .size(12.0)
                                .color(MUTED),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.connected {
                            if secondary_button(ui, "Disconnect", !self.uploading).clicked() {
                                self.cmd(Cmd::Disconnect);
                            }
                            ui.add_space(6.0);
                            status_pill(ui, SUCCESS, &self.model);
                        } else {
                            status_pill(ui, MUTED, "Not connected");
                        }
                        if self.busy {
                            ui.add_space(6.0);
                            ui.add(egui::Spinner::new().color(ACCENT));
                        }
                    });
                });
            });
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            let h = ui.available_height();
            ui.add_space((h * 0.5 - 250.0).max(20.0));
            card_frame()
                .inner_margin(egui::Margin::same(28.0))
                .show(ui, |ui| {
                    ui.set_width(460.0);
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.vertical_centered(|ui| {
                            ui.add(
                                egui::Image::new(&self.logo).fit_to_exact_size(Vec2::splat(72.0)),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("Connect your Switch")
                                    .size(22.0)
                                    .family(bold())
                                    .color(TEXT),
                            );
                            ui.label(
                                RichText::new(
                                    "Send games and files over USB, no app subscription needed.",
                                )
                                .color(MUTED),
                            );
                        });
                        ui.add_space(18.0);
                        step(
                            ui,
                            1,
                            "Open an MTP responder on the Switch",
                            "For example DBI → Run MTP responder.",
                        );
                        step(
                            ui,
                            2,
                            "Plug the USB cable into your Mac",
                            "Quit MacDroid, OpenMTP and Image Capture first.",
                        );
                        step(
                            ui,
                            3,
                            "Pick the device and connect",
                            "SwitchDrop takes care of the rest.",
                        );
                        ui.add_space(14.0);

                        ui.horizontal(|ui| {
                            let text = if self.devices.is_empty() {
                                "No MTP device found".to_string()
                            } else {
                                self.devices.get(self.sel_dev).cloned().unwrap_or_default()
                            };
                            egui::ComboBox::from_id_salt("device")
                                .width(ui.available_width() - 96.0)
                                .selected_text(RichText::new(text).color(TEXT))
                                .show_ui(ui, |ui| {
                                    for (n, d) in self.devices.iter().enumerate() {
                                        ui.selectable_value(&mut self.sel_dev, n, d);
                                    }
                                });
                            if secondary_button(ui, "Rescan", !self.busy).clicked() {
                                self.cmd(Cmd::Scan { all: self.show_all });
                            }
                        });
                        ui.add_space(4.0);
                        if ui
                            .checkbox(
                                &mut self.show_all,
                                RichText::new("Show all USB devices").color(MUTED),
                            )
                            .changed()
                        {
                            self.cmd(Cmd::Scan { all: self.show_all });
                        }
                        ui.add_space(12.0);

                        let can = !self.devices.is_empty() && !self.busy;
                        ui.columns(2, |cols| {
                            if primary_button(&mut cols[0], "Connect", can, true).clicked() {
                                self.error.clear();
                                self.cmd(Cmd::Connect {
                                    idx: self.sel_dev,
                                    admin: false,
                                });
                            }
                            if secondary_button_wide(&mut cols[1], "Connect as admin", can)
                                .on_hover_text(
                                    "Asks for your Mac password so ptpcamerad can be stopped",
                                )
                                .clicked()
                            {
                                self.error.clear();
                                self.cmd(Cmd::Connect {
                                    idx: self.sel_dev,
                                    admin: true,
                                });
                            }
                        });

                        if !self.error.is_empty() {
                            ui.add_space(12.0);
                            error_box(ui, &self.error);
                        }
                    });
                });
        });
    }

    fn storage_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("storages")
            .resizable(false)
            .exact_width(250.0)
            .frame(
                egui::Frame::none()
                    .fill(SURFACE)
                    .inner_margin(egui::Margin::symmetric(16.0, 16.0)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                section_title(ui, "STORAGE");
                ui.add_space(6.0);
                let mut clicked = None;
                for (i, s) in self.storages.iter().enumerate() {
                    let selected = i == self.sel_storage;
                    let frame = egui::Frame::none()
                        .fill(if selected { CARD_ACTIVE } else { CARD })
                        .rounding(10.0)
                        .stroke(Stroke::new(1.0_f32, if selected { ACCENT } else { BORDER }))
                        .inner_margin(egui::Margin::same(12.0));
                    let r = frame
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(s.name()).family(semibold()).color(TEXT));
                            ui.add_space(6.0);
                            let used = s.max.saturating_sub(s.free);
                            let frac = if s.max == 0 {
                                0.0
                            } else {
                                used as f32 / s.max as f32
                            };
                            bar(ui, frac, 6.0, if selected { ACCENT } else { MUTED_STRONG });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "{} free of {}",
                                    human(s.free),
                                    human(s.max)
                                ))
                                .size(12.0)
                                .color(MUTED),
                            );
                        })
                        .response;
                    let resp = ui.interact(r.rect, ui.id().with(("storage", i)), Sense::click());
                    if resp.hovered() && !selected {
                        ui.painter()
                            .rect_stroke(r.rect, 10.0, Stroke::new(1.0_f32, MUTED_STRONG));
                    }
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                    ui.add_space(8.0);
                }
                if let Some(i) = clicked {
                    self.sel_storage = i;
                    self.path.clear();
                    self.reload();
                }
            });
    }

    fn transfers_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("transfers")
            .resizable(true)
            .default_height(230.0)
            .min_height(140.0)
            .frame(
                egui::Frame::none()
                    .fill(SURFACE)
                    .inner_margin(egui::Margin::symmetric(20.0, 14.0)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                let done_n = self
                    .queue
                    .iter()
                    .filter(|q| q.status == Status::Done)
                    .count();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Transfers")
                            .size(16.0)
                            .family(bold())
                            .color(TEXT),
                    );
                    if !self.queue.is_empty() {
                        chip(ui, &format!("{done_n} of {} done", self.queue.len()));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_button(
                            ui,
                            "Clear all",
                            !self.uploading && !self.queue.is_empty(),
                        )
                        .clicked()
                        {
                            self.queue.clear();
                        }
                        if secondary_button(ui, "Clear completed", !self.uploading && done_n > 0)
                            .clicked()
                        {
                            self.queue.retain(|q| q.status != Status::Done);
                        }
                        let can_send = self.connected
                            && !self.uploading
                            && self
                                .queue
                                .iter()
                                .any(|q| matches!(q.status, Status::Pending | Status::Failed(_)));
                        if primary_button(ui, "Send", can_send, false).clicked() {
                            self.start();
                        }
                        ui.add_space(8.0);
                        ui.checkbox(
                            &mut self.auto_send,
                            RichText::new("Send on drop").color(MUTED),
                        );
                    });
                });

                let total: u64 = self.queue.iter().map(|q| q.size).sum();
                let done: u64 = self.queue.iter().map(|q| q.done).sum();
                if total > 0 {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let w = ui.available_width() - 150.0;
                        ui.allocate_ui(Vec2::new(w, 10.0), |ui| {
                            bar(ui, done as f32 / total as f32, 8.0, ACCENT)
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{} / {}", human(done), human(total)))
                                    .size(12.0)
                                    .color(MUTED),
                            );
                        });
                    });
                }
                ui.add_space(10.0);

                if self.queue.is_empty() {
                    ui.add_space(10.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Nothing queued yet. Drop files on the window to start.")
                                .color(MUTED),
                        );
                    });
                    return;
                }

                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        for q in &self.queue {
                            transfer_row(ui, q);
                            ui.add_space(6.0);
                        }
                    });
            });
    }

    fn browser(&mut self, ui: &mut egui::Ui) {
        // Breadcrumbs + actions
        let mut nav: Option<usize> = None; // new path length
        ui.horizontal(|ui| {
            let root = self
                .storages
                .get(self.sel_storage)
                .map(|s| s.name())
                .unwrap_or_default();
            if crumb(ui, &root, self.path.is_empty()) {
                nav = Some(0);
            }
            for (i, (_, name)) in self.path.iter().enumerate() {
                ui.label(RichText::new("›").color(MUTED).size(16.0));
                if crumb(ui, name, i + 1 == self.path.len()) {
                    nav = Some(i + 1);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if secondary_button(ui, "Refresh", true).clicked() {
                    self.reload();
                }
                if secondary_button(ui, "↑  Up", !self.path.is_empty()).clicked() {
                    nav = Some(self.path.len().saturating_sub(1));
                }
            });
        });
        if let Some(n) = nav {
            if n != self.path.len() {
                self.path.truncate(n);
                self.reload();
            }
        }
        ui.add_space(10.0);

        if !self.error.is_empty() {
            let mut dismiss = false;
            ui.horizontal(|ui| {
                let w = ui.available_width() - 90.0;
                ui.allocate_ui(Vec2::new(w, 0.0), |ui| error_box(ui, &self.error));
                if secondary_button(ui, "Dismiss", true).clicked() {
                    dismiss = true;
                }
            });
            if dismiss {
                self.error.clear();
            }
            ui.add_space(10.0);
        }

        drop_hint(ui, &self.current_label());
        ui.add_space(10.0);

        // Folder contents
        let mut go = None;
        card_frame()
            .inner_margin(egui::Margin::symmetric(6.0, 6.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(ui.available_height());
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        if self.loading {
                            ui.add_space(30.0);
                            ui.vertical_centered(|ui| {
                                ui.add(egui::Spinner::new().color(ACCENT).size(22.0))
                            });
                        } else if self.entries.is_empty() {
                            ui.add_space(30.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("This folder is empty").color(MUTED))
                            });
                        }
                        for e in &self.entries {
                            if file_row(ui, e) && e.is_dir {
                                go = Some((e.handle, e.name.clone()));
                            }
                        }
                    });
            });
        if let Some(p) = go {
            self.path.push(p);
            self.reload();
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_events();

        // ── Drag and drop ──
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            if self.connected && self.storage_id().is_some() {
                for f in dropped {
                    if let Some(p) = f.path {
                        self.add_dropped(&p);
                    }
                }
                if self.auto_send {
                    self.start();
                }
            } else {
                self.error = "Connect to your Switch and pick a destination first.".into();
            }
        }
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());

        self.header(ctx);

        if self.connected {
            self.transfers_panel(ctx);
            self.storage_panel(ctx);
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::none()
                        .fill(BG)
                        .inner_margin(egui::Margin::symmetric(20.0, 16.0)),
                )
                .show(ctx, |ui| self.browser(ui));
        } else {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::none()
                        .fill(BG)
                        .inner_margin(egui::Margin::same(20.0)),
                )
                .show(ctx, |ui| self.welcome(ui));
        }

        if hovering {
            drop_overlay(
                ctx,
                if self.connected {
                    format!("Drop to send to {}", self.current_label())
                } else {
                    "Connect to your Switch first".into()
                },
            );
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.tx.send(Cmd::Disconnect);
        thread::sleep(std::time::Duration::from_millis(300));
    }
}

// ───────────────────────────── Small widgets ─────────────────────────────

fn transfer_row(ui: &mut egui::Ui, q: &QItem) {
    let name = q
        .local
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    card_frame()
        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                status_icon(ui, &q.status);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new(&name).family(semibold()).color(TEXT));
                    ui.label(
                        RichText::new(format!("→ {}", q.dest))
                            .size(12.0)
                            .color(MUTED),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (text, color) = match &q.status {
                        Status::Pending => ("Waiting".to_string(), MUTED),
                        Status::Running => {
                            let pct = if q.size == 0 {
                                100.0
                            } else {
                                q.done as f32 * 100.0 / q.size as f32
                            };
                            (format!("{pct:.0}%"), ACCENT)
                        }
                        Status::Done => ("Done".to_string(), SUCCESS),
                        Status::Failed(_) => ("Failed".to_string(), DANGER),
                    };
                    ui.label(RichText::new(text).family(semibold()).color(color));
                    ui.add_space(10.0);
                    ui.label(RichText::new(human(q.size)).size(12.0).color(MUTED));
                });
            });
            if q.status == Status::Running {
                ui.add_space(6.0);
                let f = if q.size == 0 {
                    1.0
                } else {
                    q.done as f32 / q.size as f32
                };
                bar(ui, f, 6.0, ACCENT);
            }
            if let Status::Failed(e) = &q.status {
                ui.add_space(4.0);
                ui.label(RichText::new(e).size(12.0).color(DANGER));
            }
        });
}

/// One row in the folder browser. Returns true when clicked.
fn file_row(ui: &mut egui::Ui, e: &ObjectInfo) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 8.0, CARD_HOVER);
        if e.is_dir {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 22.0, rect.center().y),
        Vec2::new(18.0, 16.0),
    );
    if e.is_dir {
        paint_folder(p, icon_rect);
    } else {
        paint_file(p, icon_rect);
    }
    p.text(
        egui::pos2(rect.left() + 44.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &e.name,
        egui::FontId::new(
            14.0,
            if e.is_dir {
                semibold()
            } else {
                egui::FontFamily::Proportional
            },
        ),
        TEXT,
    );
    let right = if e.is_dir {
        "›".to_string()
    } else {
        human(e.size as u64)
    };
    p.text(
        egui::pos2(rect.right() - 14.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        right,
        egui::FontId::proportional(if e.is_dir { 18.0 } else { 12.0 }),
        MUTED,
    );
    resp.clicked()
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("SwitchDrop")
        .with_inner_size([1000.0, 700.0])
        .with_min_inner_size([780.0, 560.0])
        .with_drag_and_drop(true);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(ICON_PNG) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "SwitchDrop",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
