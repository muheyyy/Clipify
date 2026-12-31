use super::{echo, *};
use std::collections::{BTreeSet, HashMap};
use windows::Win32::{
    Foundation::CloseHandle,
    Media::Audio::*,
    System::{Com::*, Diagnostics::ToolHelp::*},
};

type Tree = HashMap<u32, (u32, String)>;
fn processes() -> Tree {
    let mut tree = Tree::new();
    unsafe {
        let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return tree;
        };
        let mut row = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(h, &mut row);
        while ok.is_ok() {
            let len = row
                .szExeFile
                .iter()
                .position(|v| *v == 0)
                .unwrap_or(row.szExeFile.len());
            tree.insert(
                row.th32ProcessID,
                (
                    row.th32ParentProcessID,
                    String::from_utf16_lossy(&row.szExeFile[..len]).to_ascii_lowercase(),
                ),
            );
            ok = Process32NextW(h, &mut row);
        }
        let _ = CloseHandle(h);
    }
    tree
}
fn rust_parent(mut pid: u32, tree: &Tree) -> Option<u32> {
    for _ in 0..10 {
        let (parent, exe) = tree.get(&pid)?;
        match exe.as_str() {
            "rustcord.exe" => return Some(pid),
            "msedgewebview2.exe" => pid = *parent,
            _ => return None,
        }
    }
    None
}
pub(super) fn webview_owner(pid: u32) -> Option<echo::Client> {
    use std::time::{Duration, Instant};
    thread_local! {static TREE:std::cell::RefCell<Option<(Instant,Tree)>>=const{std::cell::RefCell::new(None)};}
    TREE.with(|slot| {
        let mut cached = slot.borrow_mut();
        if cached
            .as_ref()
            .is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(2))
        {
            *cached = Some((Instant::now(), processes()));
        }
        let owner = rust_parent(pid, &cached.as_ref()?.1)?;
        echo::identify(&echo::image_path(owner)?).filter(|c| c.exe == "rustcord.exe")
    })
}
pub(super) fn running_clients() -> Vec<String> {
    let mut found = BTreeSet::new();
    for (pid, (_, exe)) in processes() {
        if setup::DISCORD.contains(&exe.as_str()) {
            if let Some(c) = echo::client(pid) {
                found.insert(format!("Running · {} · {}", c.name, exe));
            }
        }
    }
    found.into_iter().collect()
}
fn scan() -> Vec<String> {
    let mut lines = running_clients();
    let start = lines.len();
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            lines.push("Windows audio unavailable".into());
            return lines;
        }
        let result: windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
        if let Ok(e) = result {
            for d in list_audio_devices()
                .into_iter()
                .filter(|d| d.kind == "render")
            {
                let Ok(sessions) = echo::manager(&e, &d.id).and_then(|m| echo::sessions(&m)) else {
                    continue;
                };
                for (pid, _) in sessions {
                    if pid == std::process::id() {
                        continue;
                    }
                    let Some(path) = echo::image_path(pid) else {
                        continue;
                    };
                    let exe = path.rsplit('\\').next().unwrap_or_default();
                    let name = echo::client(pid)
                        .map(|c| format!("{} · ", c.name))
                        .unwrap_or_default();
                    lines.push(format!(
                        "{name}{exe} · PID {pid} → {}",
                        display_name(&d.name)
                    ));
                }
            }
        } else {
            lines.push("Could not read Windows audio sessions".into())
        }
        CoUninitialize();
    }
    if lines.len() == start {
        lines.push("No active playback detected. Play audio and scan again.".into())
    }
    lines
}
#[derive(Default)]
pub struct Detector {
    pending: Option<Receiver<Vec<String>>>,
    rows: Vec<String>,
}
impl Detector {
    pub fn show(&mut self, ui: &mut Ui) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(rows) => {
                    self.rows = rows;
                    self.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.rows = vec!["Scan failed".into()];
                }
                _ => {}
            }
        }
        ui.horizontal(|ui| {
            if self.pending.is_some() {
                ui.spinner();
                ui.label("Checking playback…");
            } else if art::text_button(ui, "Detect EXEs", false).clicked() {
                let (tx, rx) = std::sync::mpsc::channel();
                self.pending = Some(rx);
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(scan());
                    ctx.request_repaint();
                });
            }
            if !self.rows.is_empty() && ui.button("Hide results").clicked() {
                self.rows.clear()
            }
        });
        if !self.rows.is_empty() {
            ScrollArea::vertical()
                .id_salt("exe_results")
                .max_height(155.)
                .show(ui, |ui| {
                    for line in &self.rows {
                        ui.label(line);
                    }
                });
        }
    }
}
#[test]
fn webview_is_scoped_to_rustcord() {
    let mut tree = Tree::from([
        (1, (0, "rustcord.exe".into())),
        (2, (1, "msedgewebview2.exe".into())),
        (3, (2, "msedgewebview2.exe".into())),
    ]);
    assert_eq!(rust_parent(3, &tree), Some(1));
    tree.insert(1, (0, "other.exe".into()));
    assert_eq!(rust_parent(3, &tree), None);
    tree.insert(2, (3, "msedgewebview2.exe".into()));
    assert_eq!(rust_parent(3, &tree), None);
}
#[test]
#[ignore = "Read-only Windows audio session inspection"]
fn live_detector() {
    for line in scan() {
        if line.contains("Discord") || line.contains("RustCord") {
            println!("{line}")
        }
    }
}
