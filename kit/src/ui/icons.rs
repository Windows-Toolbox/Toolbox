//! The programs' icons in our windows: loaded beside the drawing, remembered, a letter where an exe has none.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use egui::emath::GuiRounding;
use egui::{Color32, FontId, Rect, Sense, TextureHandle, TextureOptions, vec2};

/// The grounds of the letter tiles; white is easy to read on each (at least 4.5:1).
const TILES: [Color32; 8] = [
    Color32::from_rgb(0x2b, 0x6c, 0xb0),
    Color32::from_rgb(0x2f, 0x85, 0x5a),
    Color32::from_rgb(0x4a, 0x55, 0x68),
    Color32::from_rgb(0x9a, 0x65, 0x16),
    Color32::from_rgb(0x9b, 0x2c, 0x2c),
    Color32::from_rgb(0x5a, 0x67, 0xd8),
    Color32::from_rgb(0xc0, 0x56, 0x21),
    Color32::from_rgb(0x6b, 0x46, 0xc1),
];

/// A picture nobody has drawn for this many passes is forgotten – those of other zoom steps and of replaced exes.
const KEPT: u64 = 1000;

/// The icon of a program, `side` points wide and high: the one in its `exe`, else a tile with the first letter of
/// `name` in a colour that belongs to `id`. `stamp` is the file's time and length (`None` = not known): when it
/// changes the icon is read again, and the old one stays until the new one is there. The first time the place is
/// empty for a moment. Never waits for the disk (except after `load_icons_directly`).
pub fn program_icon_tile(ui: &mut egui::Ui, id: &str, name: &str, exe: Option<&Path>, stamp: Option<(u64, u64)>, side: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    // On whole pixels, or the picture would go soft.
    let scale = ui.ctx().pixels_per_point();
    let px = (side * scale).round().clamp(1.0, 1024.0) as u32;
    let rect = Rect::from_min_size(rect.min.round_to_pixels(scale), vec2(side, side).round_to_pixels(scale));
    match exe.map_or(Shown::Letter, |exe| picture(ui.ctx(), Key { exe: exe.to_owned(), stamp, px })) {
        Shown::Nothing => {}
        Shown::Picture(texture) => {
            let all = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(texture.id(), rect, all, Color32::WHITE);
        }
        Shown::Letter => {
            ui.painter().rect_filled(rect, side / 4.0, tile_color(id));
            let letter = ui.painter().layout_no_wrap(letter(name, id), FontId::proportional(side / 2.0), Color32::WHITE);
            // The letter itself in the middle, not its line with the room for g and y.
            ui.painter().galley(rect.center() - letter.mesh_bounds.center().to_vec2(), letter, Color32::WHITE);
        }
    }
    response
}

/// Icons are read while drawing instead of beside it, in this context from now on: for tests, whose first picture
/// must be the final one.
pub fn load_icons_directly(ctx: &egui::Context) {
    Icons::of(ctx).lock().direct = true;
}

fn letter(name: &str, id: &str) -> String {
    let first = name.chars().chain(id.chars()).find(|c| c.is_alphanumeric());
    first.map_or("?".to_owned(), |c| c.to_uppercase().collect())
}

/// The same for the same id, for ever: FNV-1a – Rust's own hasher may change with the next version.
fn tile_color(id: &str) -> Color32 {
    let hash = id.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    TILES[(hash % TILES.len() as u32) as usize]
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    exe: PathBuf,
    stamp: Option<(u64, u64)>,
    px: u32,
}

struct Slot {
    /// `None` = being read; `Some(None)` = the exe has no icon.
    read: Option<Option<TextureHandle>>,
    /// The pass it was last drawn in.
    drawn: u64,
}

#[derive(Default)]
struct Store {
    slots: HashMap<Key, Slot>,
    /// What the worker still has to read.
    queue: VecDeque<Key>,
    /// There is a worker. It ends when the queue is empty.
    working: bool,
    direct: bool,
}

/// The icons of one context (its textures belong to it).
#[derive(Clone, Default)]
struct Icons(Arc<Mutex<Store>>);

impl Icons {
    fn of(ctx: &egui::Context) -> Icons {
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Icons>(egui::Id::unique("kit.program_icons")).clone())
    }

    fn lock(&self) -> MutexGuard<'_, Store> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Reads what is in the queue, then has the window drawn again.
    fn work(&self, ctx: &egui::Context) {
        loop {
            let key = {
                let mut store = self.lock();
                let Some(key) = store.queue.pop_front() else {
                    store.working = false;
                    break;
                };
                key
            };
            // Without the lock: the window goes on drawing meanwhile.
            let read = read(ctx, &key);
            if let Some(slot) = self.lock().slots.get_mut(&key) {
                slot.read = Some(read);
            }
        }
        ctx.request_repaint();
    }
}

enum Shown {
    Picture(TextureHandle),
    Letter,
    /// Not read yet, and there is no older one.
    Nothing,
}

fn read(ctx: &egui::Context, key: &Key) -> Option<TextureHandle> {
    let rgba = crate::icon::exe_icon(&key.exe, key.px)?;
    let size = key.px as usize;
    let image = egui::ColorImage::from_rgba_unmultiplied([size, size], &rgba);
    Some(ctx.load_texture("program icon", image, TextureOptions::LINEAR))
}

/// What to draw for `key` now; what is not known yet is read.
fn picture(ctx: &egui::Context, key: Key) -> Shown {
    let pass = ctx.cumulative_pass_nr();
    let icons = Icons::of(ctx);
    let mut store = icons.lock();
    if !store.slots.contains_key(&key) {
        store.slots.retain(|_, s| pass.saturating_sub(s.drawn) < KEPT);
        store.slots.insert(key.clone(), Slot { read: None, drawn: pass });
        store.queue.push_back(key.clone());
        let direct = store.direct;
        if direct || !store.working {
            store.working = true;
            drop(store);
            let (worker, window) = (icons.clone(), ctx.clone());
            let started = !direct && std::thread::Builder::new().name("program icons".into()).spawn(move || worker.work(&window)).is_ok();
            if !started {
                icons.work(ctx);
            }
            store = icons.lock();
        }
    }
    // The picture itself, else the one of this exe that was drawn last: of its old version, or in another size.
    let slots = store.slots.iter_mut().filter(|(k, s)| k.exe == key.exe && s.read.is_some());
    let best = slots.max_by_key(|(k, s)| (**k == key, k.px == key.px, s.drawn, k.px));
    let shown = match best {
        Some((_, slot)) => {
            slot.drawn = pass;
            match &slot.read {
                Some(Some(texture)) => Shown::Picture(texture.clone()),
                _ => Shown::Letter,
            }
        }
        None => Shown::Nothing,
    };
    if let Some(slot) = store.slots.get_mut(&key) {
        slot.drawn = pass;
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icon::tests::{Temp, plain_exe};
    use egui::{Shape, TextureId};
    use std::sync::mpsc;
    use std::time::Duration;

    /// What one pass draws for a tile at 10.3/10.3: the pictures with their places, and the grounds of letter tiles.
    fn draw(ctx: &egui::Context, exe: Option<&Path>, stamp: Option<(u64, u64)>) -> (Vec<(TextureId, Rect)>, Vec<Color32>) {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(200.0, 200.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let at = Rect::from_min_size(egui::pos2(10.3, 10.3), vec2(100.0, 100.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                let response = program_icon_tile(ui, "demo", "Kit demo", exe, stamp, 22.0);
                assert_eq!(response.rect.size(), vec2(22.0, 22.0));
            });
        });
        out.textures_delta.clear(); // nobody shows it
        let (mut pictures, mut tiles) = (vec![], vec![]);
        for s in out.shapes {
            match s.shape {
                Shape::Rect(r) if r.brush.is_some() => pictures.push((r.fill_texture_id(), r.rect)),
                Shape::Rect(r) if TILES.contains(&r.fill) => tiles.push(r.fill),
                Shape::Mesh(m) => pictures.push((m.texture_id, m.calc_bounds())),
                _ => {}
            }
        }
        (pictures, tiles)
    }

    /// A context and a receiver that hears its repaint requests.
    fn context() -> (egui::Context, mpsc::Receiver<()>) {
        let ctx = egui::Context::default();
        let (send, heard) = mpsc::channel();
        ctx.set_request_repaint_callback(move |_| {
            let _ = send.send(());
        });
        (ctx, heard)
    }

    /// Draws until egui has nothing left to repaint, and forgets the requests so far: only then does it pass on the
    /// next one.
    fn settle(ctx: &egui::Context, heard: &mpsc::Receiver<()>) {
        while ctx.has_requested_repaint() {
            draw(ctx, None, None);
        }
        while heard.try_recv().is_ok() {}
    }

    /// Until nothing is being read; then the repaint must have been asked for.
    fn wait(ctx: &egui::Context, heard: &mpsc::Receiver<()>) {
        loop {
            heard.recv_timeout(Duration::from_secs(20)).expect("no repaint after loading");
            let store = Icons::of(ctx);
            let store = store.lock();
            if !store.working && store.slots.values().all(|s| s.read.is_some()) {
                return;
            }
        }
    }

    #[test]
    fn the_tile_colour_belongs_to_the_id() {
        let colours = ["cube_game", "last_bastion", "hardware_monitor", "discord_plus", "multiclaude", "screen_zones", ""].map(|id| tile_color(id).to_hex());
        assert_eq!(colours, ["#6b46c1ff", "#4a5568ff", "#9b2c2cff", "#2b6cb0ff", "#2b6cb0ff", "#5a67d8ff", "#5a67d8ff"]);
    }

    #[test]
    fn the_letter() {
        assert_eq!(letter("Cube Game", "x"), "C");
        assert_eq!(letter("  „über“", "x"), "Ü");
        assert_eq!(letter("", "last_bastion"), "L");
        assert_eq!(letter("…", ""), "?");
    }

    #[test]
    fn white_is_readable_on_every_tile() {
        let light = |c: u8| {
            let c = c as f64 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        for t in TILES {
            let ground = 0.2126 * light(t.r()) + 0.7152 * light(t.g()) + 0.0722 * light(t.b());
            assert!(1.05 / (ground + 0.05) >= 4.5, "{t:?}");
        }
    }

    #[test]
    fn directly_the_first_pass_has_the_picture() {
        let file = Temp::new("direct.exe", &plain_exe([200, 10, 10]));
        let (ctx, _heard) = context();
        load_icons_directly(&ctx);
        let (pictures, tiles) = draw(&ctx, Some(&file.0), Some((1, 1)));
        assert_eq!((pictures.len(), tiles.len()), (1, 0));
        // 10.3 is between two pixels: the picture is not.
        assert_eq!(pictures[0].1, Rect::from_min_size(egui::pos2(10.0, 10.0), vec2(22.0, 22.0)));
        // The same one again, not a second.
        assert_eq!(draw(&ctx, Some(&file.0), Some((1, 1))).0, pictures);
        assert_eq!(Icons::of(&ctx).lock().slots.len(), 1);
    }

    #[test]
    fn without_an_icon_a_letter() {
        let text = Temp::new("letter.txt", b"no exe");
        let (ctx, _heard) = context();
        load_icons_directly(&ctx);
        for exe in [None, Some(text.0.as_path())] {
            assert_eq!(draw(&ctx, exe, None), (vec![], vec![tile_color("demo")]));
        }
        // "None" is remembered too.
        let icons = Icons::of(&ctx);
        assert!(icons.lock().slots.values().all(|s| matches!(s.read, Some(None))));
        draw(&ctx, Some(&text.0), None);
        assert_eq!(icons.lock().slots.len(), 1);
    }

    #[test]
    fn beside_the_drawing_the_old_one_stays() {
        let file = Temp::new("beside.exe", &plain_exe([200, 10, 10]));
        let (ctx, heard) = context();
        draw(&ctx, None, None);
        settle(&ctx, &heard);
        let first = draw(&ctx, Some(&file.0), Some((1, 1)));
        assert!(first.1.is_empty(), "no letter while the icon is being read");
        wait(&ctx, &heard);
        let old = draw(&ctx, Some(&file.0), Some((1, 1))).0;
        assert_eq!(old.len(), 1);

        // A new version of the file. With `working` set no worker starts, so the moment in between can be looked at.
        let icons = Icons::of(&ctx);
        std::fs::write(&file.0, plain_exe([10, 200, 10])).unwrap();
        icons.lock().working = true;
        for _ in 0..3 {
            assert_eq!(draw(&ctx, Some(&file.0), Some((2, 2))).0, old);
        }
        assert_eq!(icons.lock().queue.len(), 1, "asked for once");
        icons.work(&ctx);
        let new = draw(&ctx, Some(&file.0), Some((2, 2))).0;
        assert_eq!(new.len(), 1);
        assert_ne!(new[0].0, old[0].0);

        // The worker has ended; the next file gets a new one.
        assert!(!icons.lock().working);
        settle(&ctx, &heard);
        let other = Temp::new("beside-2.exe", &plain_exe([10, 10, 200]));
        draw(&ctx, Some(&other.0), None);
        wait(&ctx, &heard);
        assert_eq!(draw(&ctx, Some(&other.0), None).0.len(), 1);
    }

    #[test]
    fn another_zoom_reads_another_size() {
        let file = Temp::new("zoom.exe", &plain_exe([200, 10, 10]));
        let (ctx, _heard) = context();
        load_icons_directly(&ctx);
        draw(&ctx, Some(&file.0), None);
        ctx.set_zoom_factor(1.5);
        draw(&ctx, Some(&file.0), None);
        let (pictures, _) = draw(&ctx, Some(&file.0), None);
        assert_eq!(pictures[0].1.size() * 1.5, vec2(33.0, 33.0));
        let mut sizes: Vec<u32> = Icons::of(&ctx).lock().slots.keys().map(|k| k.px).collect();
        sizes.sort();
        assert_eq!(sizes, [22, 33]);
        // Those nobody draws any more go when something new comes.
        Icons::of(&ctx).lock().slots.values_mut().for_each(|s| s.drawn = 0);
        (0..KEPT).for_each(|_| drop(draw(&ctx, None, None)));
        draw(&ctx, Some(&file.0), Some((3, 3)));
        assert_eq!(Icons::of(&ctx).lock().slots.len(), 1);
    }
}
