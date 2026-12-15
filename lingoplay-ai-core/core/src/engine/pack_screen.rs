//! A pack-only frame is a set of independently positioned translations.
//! Never send OCR misses to the worker or reuse provider-generated entries.
use super::*;
use crate::snapshot;

#[derive(Default)]
pub(super) struct Screen {
    visible: HashMap<String, TranslationEvent>,
    missed: HashMap<String, Instant>,
    resolution: (u32, u32),
    background: Option<Background>,
    masks: Vec<[f64; 4]>,
    regions: Vec<Region>,
    counts: Option<(usize, usize)>,
    last_frame: Option<(Arc<Crop>, Instant)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Region {
    id: String,
    rect: [f64; 4],
    enabled: bool,
}

fn selected_regions(cfg: &Config, ix: f64, iy: f64) -> Vec<Region> {
    let Some(shown) = cfg.shown.get(&cfg.profile) else {
        return vec![];
    };
    let Some(mode) = shown
        .pages
        .iter()
        .find_map(|(id, on)| id.strip_prefix("roi_mode_").filter(|_| *on))
    else {
        return vec![];
    };
    let prefix = if mode == "combined" {
        "roi_".to_owned()
    } else {
        format!("roi_{mode}-")
    };
    let (w, h) = (1. - 2. * ix, 1. - 2. * iy);
    cfg.areas
        .iter()
        .filter(|a| a.id.starts_with(&prefix))
        .map(|a| {
            // Profile 1.1.0 clipped the last help rows, taller dialogue
            // and the gap between the notification and phone regions.
            // Keep custom rectangles and all enabled flags intact.
            let [x, y, rw, rh] = match (a.id.as_str(), [a.x, a.y, a.w, a.h]) {
                ("roi_game-help", [0.018, 0.17, 0.31, 0.15]) => [0.01, 0.15, 0.32, 0.30],
                ("roi_game-subtitle", [0.2, 0.8, 0.59, 0.12]) => [0.15, 0.755, 0.70, 0.17],
                ("roi_game-call", [0.7, 0.79, 0.29, 0.19]) => [0.56, 0.16, 0.43, 0.82],
                ("roi_phone-phone_body", [0.56, 0.19, 0.24, 0.69]) => [0.34, 0.06, 0.65, 0.90],
                _ => [a.x, a.y, a.w, a.h],
            };
            Region {
                id: a.id.clone(),
                enabled: a.enabled,
                rect: [ix + x * w, iy + y * h, rw * w, rh * h],
            }
        })
        .collect()
}

// Keep the union before OCR so disabled text cannot join a selected paragraph.
fn mask_regions(frame: &mut FrameData, regions: &[Region]) {
    let width = frame.w as usize;
    let mut spans = Vec::new();
    for (row, pixels) in frame.rgba.chunks_exact_mut(width * 4).enumerate() {
        let y = (row as f64 + 0.5) / frame.h as f64;
        spans.clear();
        for r in regions.iter().filter(|r| r.enabled) {
            let [x, top, w, h] = r.rect;
            if y >= top && y < top + h {
                spans.push((
                    (x * width as f64) as usize,
                    (((x + w) * width as f64).ceil() as usize).min(width),
                ));
            }
        }
        spans.sort_unstable();
        let mut end = 0;
        for &(a, b) in &spans {
            if a > end {
                pixels[end * 4..a * 4].fill(0);
            }
            end = end.max(b);
        }
        pixels[end * 4..].fill(0);
    }
}

fn includes(regions: &[Region], rect: [f64; 4]) -> bool {
    let [x, y, w, h] = rect;
    regions.is_empty()
        || regions.iter().any(|r| {
            let [left, top, rw, rh] = r.rect;
            r.enabled
                && (left..=left + rw).contains(&(x + w / 2.))
                && (top..=top + rh).contains(&(y + h / 2.))
        })
}

struct Scan {
    crop: Arc<Crop>,
    readings: Vec<Vec<Word>>,
    complete: bool,
}

// Keep exactly one scan in flight. Never queue older capture frames while
// the native OCR engine is still working through a busy menu.
struct Background {
    send: mpsc::SyncSender<Arc<Crop>>,
    receive: mpsc::Receiver<Scan>,
    last: Option<Scan>,
    busy: bool,
}

impl Background {
    fn start(factory: fn() -> anyhow::Result<Ocr>) -> Self {
        let (send, input) = mpsc::sync_channel::<Arc<Crop>>(1);
        let (output, receive) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let Ok(ocr) = factory() else { return };
            while let Ok(crop) = input.recv() {
                let debug = std::env::var_os("VI_TRANSLATOR_DEBUG").is_some();
                let started = std::time::Instant::now();
                let readings = read_page(&ocr, &crop, |early| {
                    let _ = output.try_send(Scan {
                        crop: crop.clone(),
                        readings: early.to_vec(),
                        complete: false,
                    });
                });
                if debug {
                    eprintln!(
                        "[pack] scan {} ms, {} readings on {}x{}",
                        started.elapsed().as_millis(),
                        readings.len(),
                        crop.w,
                        crop.h
                    );
                }
                if output
                    .send(Scan {
                        crop,
                        readings,
                        complete: true,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            send,
            receive,
            last: None,
            busy: false,
        }
    }

    /// The text last read, minus anything whose region has changed since. Never empty just because a
    /// new pass is still running: a line that is still on screen keeps its translation.
    fn read(&mut self, current: &Arc<Crop>, waiting: bool) -> Option<Vec<Vec<Word>>> {
        match self.receive.try_recv() {
            Ok(scan) => {
                self.busy = !scan.complete;
                self.last = Some(scan);
            }
            Err(mpsc::TryRecvError::Disconnected) => return None,
            Err(mpsc::TryRecvError::Empty) if waiting => return Some(vec![]),
            Err(mpsc::TryRecvError::Empty) => (),
        }
        if !self.busy
            && !self
                .last
                .as_ref()
                .is_some_and(|s| s.crop.rgba == current.rgba)
            && self.send.try_send(current.clone()).is_ok()
        {
            self.busy = true;
        }
        let mut result = Vec::new();
        if let Some(scan) = &self.last {
            for words in &scan.readings {
                let mut valid = Vec::new();
                for g in snapshot::group_text(words, false) {
                    if same_text(&scan.crop, current, g.rect) {
                        valid.extend(g.words.iter().map(|&i| words[i].clone()));
                    }
                }
                result.push(valid);
            }
        }
        Some(result)
    }
}

// Compare the text region, not the moving scenery around it. A late
// background result must never repaint a line that has left the screen.
fn same_text(old: &Crop, new: &Crop, (x, y, w, h): (u32, u32, u32, u32)) -> bool {
    if old.w != new.w || old.h != new.h || x + w > new.w || y + h > new.h || w == 0 || h == 0 {
        return false;
    }
    let mut changed = 0;
    let mut samples = 0;
    for row in (y..y + h).step_by((h / 16).max(1) as usize) {
        for col in (x..x + w).step_by((w / 100).max(1) as usize) {
            let i = ((row * old.w + col) * 4) as usize;
            let light = |c: &Crop| c.rgba[i].max(c.rgba[i + 1]).max(c.rgba[i + 2]);
            changed += usize::from(light(old).abs_diff(light(new)) > 60);
            samples += 1;
        }
    }
    // video noise and compression flicker move a few samples even on still text
    changed * 10 < samples
}

// A pale panel (phone, map, SMS card) is worth a second, dark-on-light
// reading. Sample a grid; scenery rarely passes.
fn light_tile(tile: &Crop) -> bool {
    let mut lit = 0;
    let mut total = 0;
    for row in (0..tile.h).step_by((tile.h / 40).max(4) as usize) {
        for col in (0..tile.w).step_by((tile.w / 60).max(4) as usize) {
            let (r, g, b) = tile.px(col, row);
            lit += usize::from(r.min(g).min(b) > 148);
            total += 1;
        }
    }
    total > 0 && lit * 8 > total
}

// The pink pins are frequently read as a letter joined to the place
// name. Crop the text beside the column, never the pins themselves.
fn phone_labels(phone: &Crop) -> Option<(u32, u32, u32, u32)> {
    let mut pins: Vec<(u32, u32, u32, u32)> = Vec::new();
    for y in 0..phone.h {
        for x in 0..phone.w / 2 {
            let (r, g, b) = phone.px(x, y);
            if r < 115 || r - g < 40 || b - g < 12 || r <= b {
                continue;
            }
            if let Some(p) = pins
                .iter_mut()
                .rev()
                .take(6)
                .find(|p| y <= p.3 + 2 && x.abs_diff(p.0) < phone.h / 32)
            {
                p.1 = p.1.max(x);
                p.3 = y;
            } else if pins.len() < 128 {
                pins.push((x, x, y, y));
            } else {
                return None;
            }
        }
    }
    pins.retain(|&(l, r, t, b)| r >= l + 3 && b >= t + 3 && b - t < phone.h / 20);
    let &(x, _, _, _) = pins.iter().find(|p| {
        pins.iter()
            .filter(|q| q.0.abs_diff(p.0) < phone.h / 45)
            .count()
            >= 2
    })?;
    pins.retain(|p| p.0.abs_diff(x) < phone.h / 45);
    let left = pins.iter().map(|p| p.1).max()? + phone.h / 100;
    let top = pins.iter().map(|p| p.2).min()?.saturating_sub(phone.h / 40);
    let bottom = (pins.iter().map(|p| p.3).max()? + phone.h / 40).min(phone.h);
    let right = (left + phone.h / 3).min(phone.w);
    (bottom - top > phone.h / 10).then_some((left, top, right - left, bottom - top))
}

// Every part of the picture, not just the subtitle strip. Six overlapping tiles
// catch menu labels, instructions and side panels; the light-panel reading (dark type on a pale
// panel, as the game shows objectives and hints) runs beside the bright-letters one.
fn read_page(ocr: &Ocr, crop: &Crop, early: impl FnOnce(&[Vec<Word>])) -> Vec<Vec<Word>> {
    let mut readings = Vec::new();
    let debug = std::env::var_os("VI_TRANSLATOR_DEBUG").is_some();
    let mut stage = std::time::Instant::now();
    let mut mark = |name: &str| {
        if debug {
            eprintln!("[pack]   {name} {} ms", stage.elapsed().as_millis());
            stage = std::time::Instant::now();
        }
    };
    let (fw, fh) = (crop.w as f64, crop.h as f64);
    // Locate the pale phone display, including when it moves to the
    // right or the card adds a border. Read before the full-screen passes.
    let panel = (6..=19)
        .map(|col| {
            let score = (2..=8)
                .filter(|i| {
                    let (r, g, b) = crop.px(crop.w * col / 20, crop.h * i / 10);
                    r.min(g).min(b) > 137 && r.max(g).max(b) - r.min(g).min(b) < 48
                })
                .count();
            (col, score)
        })
        .collect::<Vec<_>>();
    if let Some(run) = panel
        .split(|&(_, score)| score < 4)
        .filter(|run| (2..=8).contains(&run.len()))
        .max_by_key(|run| run.len())
    {
        let x = (run[0].0 as f64 / 20. - 0.085).max(0.);
        let width = (run.len() - 1) as f64 / 20. + 0.17;
        if let Some(phone) = Crop::from_frame(&crop.rgba, crop.w, crop.h, x, 0.04, width, 0.92)
            && let Ok(mut words) = ocr.read_panel(&phone)
        {
            if let Some((l, t, w, h)) = phone_labels(&phone)
                && let Some(labels) = Crop::from_frame(
                    &phone.rgba,
                    phone.w,
                    phone.h,
                    l as f64 / phone.w as f64,
                    t as f64 / phone.h as f64,
                    w as f64 / phone.w as f64,
                    h as f64 / phone.h as f64,
                )
                && let Ok(mut titles) = ocr.read_panel_scaled(&labels, 3.)
            {
                for word in &mut titles {
                    word.rect.0 += (fw * x) as u32 + l;
                    word.rect.1 += (fh * 0.04) as u32 + t;
                }
                readings.push(titles);
            }
            for word in &mut words {
                word.rect.0 += (fw * x) as u32;
                word.rect.1 += (fh * 0.04) as u32;
            }
            readings.push(words);
        }
    }
    if let Some(help) = Crop::from_frame(&crop.rgba, crop.w, crop.h, 0., 0.12, 0.42, 0.36)
        && help
            .rgba
            .chunks_exact(4)
            .step_by(7)
            .filter(|p| p[0].min(p[1]).min(p[2]) > 150)
            .take(32)
            .count()
            == 32
        && let Ok(mut words) = ocr.read_tile(&help)
    {
        for word in &mut words {
            word.rect.1 += (fh * 0.12) as u32;
        }
        readings.push(words);
    }
    if readings.iter().any(|words| !words.is_empty()) {
        early(&readings);
    }
    mark("phone");
    if let Ok(words) = ocr.read_screen(crop) {
        readings.push(words);
    }
    mark("screen");
    for (top, bottom) in [(0.0, 0.42), (0.29, 0.71), (0.58, 1.0)] {
        for (left, right) in [(0.0, 0.54), (0.46, 1.0)] {
            let Some(tile) = Crop::from_frame(
                &crop.rgba,
                crop.w,
                crop.h,
                left,
                top,
                right - left,
                bottom - top,
            ) else {
                continue;
            };
            // A disabled region is zero-filled. Don't upscale it twice.
            if tile.rgba.iter().all(|&b| b == 0) {
                continue;
            }
            // Dark text needs the panel pass only where there is a pale
            // panel; on ordinary scenery it finds nothing for its cost.
            let passes = if light_tile(&tile) { 2 } else { 1 };
            for read in [Ocr::read_tile, Ocr::read_panel].into_iter().take(passes) {
                if let Ok(mut words) = read(ocr, &tile) {
                    // A tile boundary can turn a long sentence into an
                    // unrelated short pack entry. Discard the whole cut row.
                    let mut cut = vec![false; words.len()];
                    for g in snapshot::group_text(&words, false) {
                        let (x, y, w, h) = g.rect;
                        let pad = (h / 3).max(2);
                        if (left > 0. && x <= pad)
                            || (right < 1. && x + w + pad >= tile.w)
                            || (top > 0. && y <= 2)
                            || (bottom < 1. && y + h + 2 >= tile.h)
                        {
                            for i in g.words {
                                cut[i] = true;
                            }
                        }
                    }
                    let mut flags = cut.into_iter();
                    words.retain(|_| !flags.next().unwrap());
                    for word in &mut words {
                        word.rect.0 += (left * fw) as u32;
                        word.rect.1 += (top * fh) as u32;
                    }
                    readings.push(words);
                }
            }
        }
    }
    mark("tiles");
    readings
}

fn hide(ctx: &Context, area: &str) {
    ctx.live.shown.lock().unwrap().remove(area);
    ctx.live.on_screen.lock().unwrap().remove(area);
    ctx.sink.emit("translation", serde_json::json!({"area":area,"en":"","segments":[],"en_segments":[],"line_h":0,"at":0,"cached":false,"stats":""}));
}

// Capture adapters can output a real black video frame with a centered
// status label. Different OCR passes may split the two words.
fn capture_notice(crop: &Crop, readings: &[Vec<Word>]) -> bool {
    let mut no = false;
    let mut status = false;
    for word in readings.iter().flatten() {
        let (x, y, w, h) = word.rect;
        let dx = (x + w / 2).abs_diff(crop.w / 2);
        let dy = (y + h / 2).abs_diff(crop.h / 2);
        if dx > crop.w / 7 || dy > crop.h / 12 {
            continue;
        }
        match word.text.trim().to_ascii_uppercase().as_str() {
            "NO" => no = true,
            "VIDEO" | "SIGNAL" => status = true,
            "NO VIDEO" | "NO SIGNAL" | "NOVIDEO" | "NOSIGNAL" => {
                no = true;
                status = true;
            }
            _ => {}
        }
    }
    no && status && (1..20).all(|row| {
        (1..32).all(|col| {
            if (9..=11).contains(&row) && (11..=21).contains(&col) {
                return true;
            }
            let (r, g, b) = crop.px(crop.w * col / 32, crop.h * row / 20);
            r.max(g).max(b) < 36
        })
    })
}

impl Screen {
    pub(super) fn clear(&mut self, ctx: &Context) {
        self.last_frame = None;
        self.missed.clear();
        self.background = None;
        self.counts = None;
        self.hide_remaining(ctx);
    }

    fn hide_remaining(&mut self, ctx: &Context) {
        for (area, _) in self.visible.drain() {
            hide(ctx, &area);
        }
    }

    pub(super) fn update(&mut self, ctx: &Context, cfg: &Config, frame: &FrameData, ocr: &Ocr) {
        let started = Instant::now();
        let private = ctx.live.screen_private.lock().unwrap().clone();
        let (ix, iy) = capture_inset(frame).unwrap_or_default();
        let regions = selected_regions(cfg, ix, iy);
        if self.masks != private || self.resolution != (frame.w, frame.h) || self.regions != regions
        {
            self.clear(ctx);
            self.regions = regions;
            self.resolution = (frame.w, frame.h);
            self.masks = private.clone();
        }
        if !self.regions.is_empty() && !self.regions.iter().any(|r| r.enabled) {
            if self.counts.is_none() {
                self.counts = Some((0, 0));
                ctx.sink
                    .emit("pack-scan", serde_json::json!({"lines":0,"matches":0}));
            }
            return;
        }
        let mut masked = snapshot::covered(frame, &private);
        if !self.regions.is_empty() {
            mask_regions(&mut masked, &self.regions);
        }
        let crop = Arc::new(Crop {
            w: frame.w,
            h: frame.h,
            rgba: masked.rgba,
        });
        let mut blocks = Vec::new();
        // A paused frame needs no repeated foreground recognition. Still
        // consume an early or completed scan as soon as it arrives.
        let unchanged = self.missed.is_empty()
            && self.last_frame.as_ref().is_some_and(|(prev, t)| {
                t.elapsed() < Duration::from_millis(250) && prev.rgba == crop.rgba
            });
        if unchanged && self.background.as_ref().is_some_and(|b| !b.busy) {
            return;
        }
        if self.background.is_none() {
            self.background = ocr.background_factory().map(Background::start);
        }
        let was_busy = self.background.as_ref().is_some_and(|b| b.busy);
        let mut readings = self
            .background
            .as_mut()
            .and_then(|b| b.read(&crop, unchanged && was_busy))
            .unwrap_or_else(|| read_page(ocr, &crop, |_| {}));
        if unchanged && was_busy && readings.is_empty() {
            return;
        }
        self.last_frame = Some((crop.clone(), started));
        let (fw, fh) = (frame.w as f64, frame.h as f64);
        // The subtitles are read from this frame, not from a cached pass: a spoken line changes
        // faster than the six tiles take. Use a single native-resolution
        // pass here so small, isolated rows still get a magnified retry.
        let top = iy + 0.755 * (1.0 - 2.0 * iy);
        let height = 1.0 - iy - top;
        {
            let start = ix + 0.09 * (1.0 - 2.0 * ix);
            let width = 1.0 - 2.0 * start;
            if let Some(strip) =
                Crop::from_frame(&crop.rgba, frame.w, frame.h, start, top, width, height)
                && let Ok(mut words) = ocr.recognize_with(&strip, ocr::Prep::Brightest)
            {
                for word in &mut words {
                    word.rect.0 += (start * fw) as u32;
                    word.rect.1 += (top * fh) as u32;
                }
                readings.insert(0, words);
            }
        }
        // A bright background can swallow the middle of a sentence. Read
        // both outlined rows together before considering individual words.
        let left = ix + 0.175 * (1.0 - 2.0 * ix);
        let top = iy + 0.769 * (1.0 - 2.0 * iy);
        if let Some(strip) = Crop::from_frame(
            &crop.rgba,
            frame.w,
            frame.h,
            left,
            top,
            1.0 - 2.0 * left,
            0.152 * (1.0 - 2.0 * iy),
        ) && let Ok(mut words) = ocr.recognize_with(&strip, ocr::Prep::Outlined)
        {
            for w in &mut words {
                w.rect.0 += (left * fw) as u32;
                w.rect.1 += (top * fh) as u32;
            }
            readings.insert(0, words);
        }
        // Padded capture cards shrink outlined lettering. Read the dialogue
        // row in isolation before a partial background match can claim it.
        if iy > 0.0 {
            let x = ix + 0.2 * (1.0 - 2.0 * ix);
            let y = iy + 0.898 * (1.0 - 2.0 * iy) - 0.025;
            if let Some(row) =
                Crop::from_frame(&crop.rgba, frame.w, frame.h, x, y, 1.0 - 2.0 * x, 0.05)
                && let Ok(mut words) = ocr.recognize_with(&row, ocr::Prep::Brightest)
            {
                for w in &mut words {
                    w.rect.0 += (x * fw) as u32;
                    w.rect.1 += (y * fh) as u32;
                }
                readings.insert(0, words);
            }
        }
        if capture_notice(&crop, &readings) {
            self.missed.clear();
            self.hide_remaining(ctx);
            if self.counts != Some((0, 0)) {
                self.counts = Some((0, 0));
                ctx.sink.emit("pack-scan", serde_json::json!({"lines":0,"matches":0}));
            }
            return;
        }
        let mut detected = Vec::new();
        for words in &readings {
            for g in snapshot::group_text(words, false) {
                if !g.words.iter().any(|&i| {
                    words[i]
                        .text
                        .chars()
                        .filter(char::is_ascii_alphabetic)
                        .count()
                        >= 2
                }) {
                    continue;
                }
                let (x, y, w, h) = g.rect;
                let rect = [x as f64, y as f64, w as f64, h as f64];
                if !detected.iter().any(|&r| overlaps(r, rect)) {
                    detected.push(rect);
                }
            }
        }
        // Only combine adjacent rows if the entire pair maps to a pack
        // sentence. Otherwise two speakers keep their independent boxes.
        for words in &readings {
            collect_caption(&ctx.memory, cfg, &crop, words, &mut blocks);
        }
        // Give every pass a chance to match the complete paragraph before
        // accepting a shorter line from a lower-resolution reading.
        for paragraphs in [true, false] {
            for words in &readings {
                collect_groups(&ctx.memory, cfg, &crop, words, &mut blocks, paragraphs);
            }
        }
        for middle in [0.898, 0.959, 0.82] {
            let x = ix + (if middle == 0.959 { 0.2 } else { 0.12 }) * (1.0 - 2.0 * ix);
            let y = iy + middle * (1.0 - 2.0 * iy) - 0.025;
            // Only retry the upper speaker if OCR actually saw a row there.
            if middle == 0.82
                && !blocks
                    .iter()
                    .any(|b| b.rect[1] > fh * 0.84 && b.rect[1] < fh * 0.91)
                && !detected.iter().any(|&[dx, dy, dw, dh]| {
                    (dy + dh / 2. - middle * fh).abs() < fh * 0.024
                        && dw > fw * 0.08
                        && (dx + dw / 2. - fw / 2.).abs() < fw * 0.12
                })
            {
                continue;
            }
            let matched = |b: &Block| {
                let [left, top, width, height] = b.rect;
                (left + width / 2.0 - fw / 2.0).abs() < fw * 0.08
                    && (top + height / 2.0 - (y + 0.025) * fh).abs() < 0.022 * fh
            };
            if blocks.iter().any(|b| {
                matched(b)
                    && b.en.split_whitespace().count() > 1
                    && !detected
                        .iter()
                        .any(|&r| overlaps(b.rect, r) && r[2] > b.rect[2] * 1.07)
            }) {
                continue;
            }
            if let Some(band) =
                Crop::from_frame(&crop.rgba, frame.w, frame.h, x, y, 1.0 - 2.0 * x, 0.05)
            {
                for mode in [
                    ocr::Prep::Brightest,
                    ocr::Prep::Outlined,
                    ocr::Prep::WhiteOrColour,
                ] {
                    if iy > 0.0 && middle == 0.898 && matches!(mode, ocr::Prep::Brightest) {
                        continue;
                    }
                    if middle != 0.82
                        && !matches!(mode, ocr::Prep::Brightest)
                        && started.elapsed() > Duration::from_millis(100)
                    {
                        break;
                    }
                    if let Ok(mut words) = ocr.recognize_with(&band, mode) {
                        for w in &mut words {
                            w.rect.0 += (x * fw) as u32;
                            w.rect.1 += (y * fh) as u32;
                        }
                        collect(&ctx.memory, cfg, &crop, &words, &mut blocks);
                        if blocks.iter().any(matched) {
                            break;
                        }
                    }
                }
            }
        }
        // Retry fragmented and missing dialogue rows independently of
        // successful matches on the other speaker or objective.
        let suspect = |b: &Block| {
            let [x, y, w, _] = b.rect;
            y > fh * 0.75
                && y < fh * 0.92
                && (x + w / 2. - fw / 2.).abs() < fw * 0.12
                && b.en.split_whitespace().count() == 1
        };
        let incomplete = detected.iter().any(|r| {
            let [x, y, w, h] = *r;
            y >= top * fh
                && y < (top + 0.152 * (1. - 2. * iy)) * fh
                && h > fh * 0.012
                && w > fw * 0.06
                && (x + w / 2. - fw / 2.).abs() < fw * 0.24
                && !blocks.iter().any(|b| overlaps(b.rect, *r))
        });
        if (incomplete
            || blocks
                .iter()
                .any(|b| suspect(b) || caption_fragment(b, &detected, fw, fh)))
            && let Some(mut band) = Crop::from_frame(
                &crop.rgba,
                frame.w,
                frame.h,
                left,
                top,
                1. - 2. * left,
                0.152 * (1. - 2. * iy),
            )
        {
            let (width, height) = (band.w as usize, band.h as usize);
            let gray: Vec<_> = band
                .rgba
                .chunks_exact(4)
                .map(|p| p[0].min(p[1]).min(p[2]))
                .collect();
            let reach = (frame.h as usize / 210).clamp(3, 9);
            for (i, p) in band.rgba.chunks_exact_mut(4).enumerate() {
                let (x, y) = (i % width, i / width);
                let ink = gray[i] > 135
                    && x >= reach
                    && x + reach < width
                    && y >= reach
                    && y + reach < height
                    && [1, width].iter().any(|step| {
                        (1..=reach).any(|d| gray[i - d * step] < 100)
                            && (1..=reach).any(|d| gray[i + d * step] < 100)
                    });
                p[..3].fill(if ink { 255 } else { 0 });
            }
            if let Ok(mut words) = ocr.recognize_with(&band, ocr::Prep::Brightest) {
                for w in &mut words {
                    w.rect.0 += (left * fw) as u32;
                    w.rect.1 += (top * fh) as u32;
                }
                let mut recovered = Vec::new();
                collect_caption(&ctx.memory, cfg, &crop, &words, &mut recovered);
                collect(&ctx.memory, cfg, &crop, &words, &mut recovered);
                for full in recovered {
                    if full.en.split_whitespace().count() < 4
                        || blocks.iter().any(|b| {
                            overlaps(b.rect, full.rect)
                                && !suspect(b)
                                && !caption_fragment(b, &detected, fw, fh)
                        })
                    {
                        continue;
                    }
                    blocks.retain(|b| !overlaps(b.rect, full.rect));
                    blocks.push(full);
                }
            }
        }
        blocks.retain(|b| {
            let [x, y, w, h] = b.rect;
            let key = memory::key_of(&b.en);
            // Keep clocks, navigation units and hardware labels in the original HUD.
            if (key == "mean" && light_panel(&crop, b.rect).is_some())
                || (b.en.trim_start().starts_with('$') && key.len() <= 8)
            {
                return false;
            }
            let hud = y < fh * 0.16 || (x < fw * 0.34 && y > fh * 0.5);
            !(hud
                && matches!(
                    key.as_str(),
                    "am" | "pm"
                        | "fps"
                        | "km"
                        | "mi"
                        | "ft"
                        | "yd"
                        | "yds"
                        | "mph"
                        | "kmh"
                        | "l1"
                        | "l2"
                        | "r1"
                        | "r2"
                ))
                && includes(&self.regions, [x / fw, y / fh, w / fw, h / fh])
                && (!caption_fragment(b, &detected, fw, fh) || light_panel(&crop, b.rect).is_some())
        });
        if ctx.cfg.lock().unwrap().revision != cfg.revision {
            return;
        }
        let counts = (detected.len(), blocks.len());
        if self.counts != Some(counts) {
            self.counts = Some(counts);
            ctx.sink.emit(
                "pack-scan",
                serde_json::json!({"lines":counts.0,"matches":counts.1}),
            );
        }
        let mut next = HashMap::new();
        blocks.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
        let ready = started.elapsed().as_secs_f64() * 1000.0;
        // The timer begins on the first *miss*, already one read after
        // the last confirmation. Allow for capture and OCR latency.
        let grace = Duration::from_millis(cfg.timing().2.clamp(160, 190));
        let mut free = 0;
        for block in blocks {
            let [x, y, w, h] = block.rect;
            let rect = [x / fw, y / fh, w / fw, h / fh];
            let dialogue = dialogue_box(rect, block.line_h / fh, iy)
                && !block.en.contains('🎮')
                && !block.en.contains('⟦')
                && light_panel(&crop, block.rect).is_none()
                && (self.regions.is_empty() || self.regions.iter().any(|r| {
                    r.enabled && matches!(r.id.as_str(), "roi_game-subtitle" | "roi_call-call_dialogue" | "roi_other-full")
                }));
            let prefix = if dialogue { "pack-caption-" } else { "pack-" };
            // Match by position, not reading order. A blinking HUD label
            // must not renumber or clear an unrelated subtitle.
            let area = self
                .visible
                .iter()
                .filter(|(key, v)| key.starts_with("pack-caption-") == dialogue
                    && v.text_box.is_some_and(|r| overlaps(r, rect)
                        || (dialogue && (r[1]+r[3]-rect[1]-rect[3]).abs() < 0.045)))
                .max_by_key(|(_, v)| (v.segments == block.segs, v.text_box.is_some_and(|r| overlaps(r, rect))))
                .map(|(key, _)| key.clone())
                .unwrap_or_else(|| {
                    loop {
                        let key = format!("{prefix}{free}");
                        free += 1;
                        if !self.visible.contains_key(&key) && !next.contains_key(&key) {
                            break key;
                        }
                    }
                });
            let old = self.visible.remove(&area);
            if let Some(prev) = &old {
                if dialogue && keep_dialogue(&mut self.missed, &area, started, prev.segments == block.segs) {
                    next.insert(area, prev.clone());
                    continue;
                }
                if !dialogue && prev.segments != block.segs
                    && fragment(&prev.en, &block.en)
                    && within_grace(&mut self.missed, &area, started, grace)
                {
                    next.insert(area, prev.clone());
                    continue;
                }
            }
            self.missed.remove(&area);
            if let Some(prev) = old.as_ref().filter(|v| {
                v.segments == block.segs
                    && v.text_box
                        .is_some_and(|b| b.iter().zip(rect).all(|(a, b)| (a - b).abs() < 0.005))
            }) {
                next.insert(area, prev.clone());
                continue;
            }
            let ev = TranslationEvent {
                area: area.clone(),
                en_segments: vec![(block.en.clone(), None)],
                en: block.en,
                segments: block.segs,
                stats: "game pack".into(),
                cached: true,
                error: None,
                line_h: block.line_h / fh,
                text_box: Some(rect),
                game_box: None,
                at: unix_ms(started),
            };
            if old.is_none_or(|v| v.en != ev.en) {
                ctx.memory.lock().unwrap().record(true, ready);
                crate::live::push(
                    &ctx.live,
                    &area,
                    &ev.en,
                    &ev.en_segments,
                    &ev.segments,
                    ev.at,
                );
            }
            let mut payload = serde_json::to_value(&ev).unwrap_or_default();
            if let Some(bg) = light_panel(&crop, block.rect) {
                payload["panel_bg"] = serde_json::json!(bg);
            }
            ctx.live
                .shown
                .lock()
                .unwrap()
                .insert(area.clone(), payload.clone());
            ctx.live.on_screen.lock().unwrap().insert(
                area.clone(),
                serde_json::json!({"en": ev.en, "ar": memory::slot_text(&ev.segments)}),
            );
            ctx.sink.emit("translation", payload);
            next.insert(area, ev);
        }
        for (area, prev) in self.visible.drain() {
            let replaced = prev.text_box.is_some_and(|r| {
                next.values()
                    .any(|v| v.text_box.is_some_and(|b| overlaps(r, b)))
            });
            if !replaced
                && next.len() < 64
                && if area.starts_with("pack-caption-") {
                    keep_dialogue(&mut self.missed, &area, started, false)
                } else {
                    within_grace(&mut self.missed, &area, started, grace)
                }
            {
                next.insert(area, prev);
            } else {
                self.missed.remove(&area);
                hide(ctx, &area);
            }
        }
        self.visible = next;
    }
}

fn dialogue_box([x, y, w, h]: [f64; 4], line: f64, inset: f64) -> bool {
    let height = 1. - 2. * inset;
    (0.755..0.91).contains(&((y - inset) / height))
        && (y + h / 2. - inset) / height < 0.92
        && (x + w / 2. - 0.5).abs() < 0.11
        && (0.014..0.045).contains(&(line / height))
}

// Missing and replacement reads share one deadline. A confirmed line keeps
// its original rectangle even when OCR jitters between one and two rows.
fn keep_dialogue(missed: &mut HashMap<String, Instant>, area: &str, now: Instant, same: bool) -> bool {
    if same {
        missed.remove(area);
        return true;
    }
    within_grace(missed, area, now, Duration::from_secs(1))
}

fn within_grace(
    missed: &mut HashMap<String, Instant>,
    area: &str,
    now: Instant,
    grace: Duration,
) -> bool {
    now.duration_since(*missed.entry(area.to_owned()).or_insert(now)) < grace
}

fn fragment(full: &str, short: &str) -> bool {
    let full = memory::key_of(full);
    let short = memory::key_of(short);
    short.len() < full.len() && format!(" {full} ").contains(&format!(" {short} "))
}

struct Block {
    en: String,
    segs: Segments,
    rect: [f64; 4],
    line_h: f64,
}

// Sample the paper inside the box. White letters on moving scenery
// must not be mistaken for dark type on a pale phone or SMS card.
fn light_panel(crop: &Crop, rect: [f64; 4]) -> Option<String> {
    let [x, y, w, h] = rect;
    if w < 4. || h < 4. || x + w > crop.w as f64 || y + h > crop.h as f64 {
        return None;
    }
    let mut samples = Vec::new();
    let mut dark = 0;
    for row in 0..12 {
        for col in 0..24 {
            let px = crop.px(
                (x + w * (col as f64 + 0.5) / 24.) as u32,
                (y + h * (row as f64 + 0.5) / 12.) as u32,
            );
            dark += usize::from(px.0.max(px.1).max(px.2) < 110);
            samples.push(px);
        }
    }
    // Narrow labels may contain more ink than paper; include margins.
    for i in 0..48 {
        let col = (x + w * (i as f64 + 0.5) / 48.) as u32;
        samples.push(crop.px(col, (y as u32).saturating_sub(2)));
        samples.push(crop.px(col, ((y + h) as u32 + 2).min(crop.h - 1)));
    }
    let (r, g, b) = *samples
        .select_nth_unstable_by_key(248, |p| p.0 + p.1 + p.2)
        .1;
    (dark >= 5
        && r.min(g).min(b) > 137
        && samples
            .iter()
            .filter(|p| (p.0 - r).abs() + (p.1 - g).abs() + (p.2 - b).abs() < 45)
            .count()
            > 165)
        .then(|| format!("#{r:02x}{g:02x}{b:02x}"))
}

fn caption_fragment(b: &Block, detected: &[[f64; 4]], fw: f64, fh: f64) -> bool {
    let [x, y, w, h] = b.rect;
    let offset = (x + w / 2. - fw / 2.).abs();
    if y < fh * 0.70 || offset > fw * 0.235 || w > fw * 0.20 || h > b.line_h * 1.6 {
        return false;
    }
    let key = memory::key_of(&b.en);
    if x >= fw * 0.60
        && y >= fh * 0.75
        && matches!(
            key.as_str(),
            "scroll" | "exit" | "back" | "select" | "set destination" | "close menu"
        )
    {
        return false;
    }
    if key.split_whitespace().count() > 3 {
        return false;
    }
    if matches!(
        key.as_str(),
        "de" | "to"
            | "the"
            | "of"
            | "and"
            | "or"
            | "we"
            | "this"
            | "it"
            | "in"
            | "at"
            | "on"
            | "a"
            | "an"
    ) {
        return true;
    }
    if offset > fw * 0.038 && key.split_whitespace().count() == 1 && y < fh * 0.92 {
        return true;
    }
    detected.iter().any(|&[dx, dy, dw, dh]| {
        let same_row = (dy + dh / 2. - y - h / 2.).abs() < h * 0.6;
        let wrapped =
            dy < y && y - dy < h * 2.35 && dw > w * 2.0 && key.split_whitespace().count() == 1;
        (same_row || wrapped) && dw > w * 1.45 && (dx + dw / 2. - fw / 2.).abs() < fw * 0.055
    })
}

fn pager_dot(word: &Word) -> bool {
    !word.text.is_empty()
        && word
            .text
            .chars()
            .all(|c| matches!(c, '0' | 'O' | 'o' | '•' | '○' | '.' | '·' | '●'))
}

fn collect_caption(
    memory: &Mutex<memory::Memory>,
    cfg: &Config,
    crop: &Crop,
    words: &[Word],
    out: &mut Vec<Block>,
) {
    let fw = crop.w as f64;
    let lines = snapshot::group_text(words, false);
    let centered: Vec<_> = lines
        .iter()
        .filter(|g| {
            let (x, y, w, _) = g.rect;
            y >= crop.h * 7 / 10 && (x + w / 2).abs_diff(crop.w / 2) <= crop.w / 12
        })
        .collect();
    for pair in centered.windows(2) {
        let (x, y, w, h) = pair[0].rect;
        let (xx, yy, ww, hh) = pair[1].rect;
        // A pager dot is not a paragraph. Let the individual instruction
        // pass recover the inline icon and the true baseline.
        if pair[0].words.iter().all(|&i| pager_dot(&words[i])) {
            continue;
        }
        if y < crop.h * 7 / 10 || yy <= y || yy - y > h.max(hh) * 5 / 2 || w.max(ww) < crop.w / 6 {
            continue;
        }
        let mut line: Vec<Word> = pair
            .iter()
            .flat_map(|g| g.words.iter().map(|&i| words[i].clone()))
            .collect();
        let raw = line
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        if raw.len() > 256 || line.len() < 5 {
            continue;
        }
        let start = x.min(xx);
        let width = (x + w).max(xx + ww) - start;
        if width as f64 > fw * 0.85 {
            continue;
        }
        let rect = [start as f64, y as f64, width as f64, (yy + hh - y) as f64];
        if out.len() >= 64 || out.iter().any(|b| overlaps(b.rect, rect)) {
            continue;
        }
        let m = memory.lock().unwrap();
        let Some(template) = lookup(&m, &cfg.target_lang, &raw, false).or_else(|| {
            for g in pair {
                let part = g
                    .words
                    .iter()
                    .map(|&i| words[i].text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                if g.words.len() >= 3 && lookup(&m, &cfg.target_lang, &part, false).is_some() {
                    return None;
                }
            }
            lookup(&m, &cfg.target_lang, &raw, true)
        }) else {
            continue;
        };
        drop(m);
        let Some(tile) = Crop::from_frame(
            &crop.rgba,
            crop.w,
            crop.h,
            rect[0] / fw,
            rect[1] / crop.h as f64,
            rect[2] / fw,
            rect[3] / crop.h as f64,
        ) else {
            continue;
        };
        for word in &mut line {
            word.rect.0 -= start;
            word.rect.1 -= y;
        }
        let segs = pack_segments(
            memory,
            &cfg.target_lang,
            &raw,
            &template,
            &ocr::colored_phrases(&tile, &line),
        );
        if !segs.is_empty() {
            out.push(Block {
                en: raw,
                segs,
                rect,
                line_h: h.max(hh) as f64,
            });
        }
    }
}

// A single highlight can be just one word in a sentence. Prefer the
// translated template; for plain packs only tint an unambiguous exact span.
fn pack_segments(
    memory: &Mutex<memory::Memory>,
    lang: &str,
    raw: &str,
    template: &str,
    colors: &[(String, String)],
) -> Segments {
    if colors.is_empty() || template.contains("<c") || template.contains('{') {
        return memory::fill(template, &[], colors);
    }
    if colors.len() == 1 && memory::key_of(&colors[0].0) == memory::key_of(raw) {
        return vec![(template.into(), Some(colors[0].1.clone()))];
    }
    let m = memory.lock().unwrap();
    let mut spans = Vec::new();
    let letter = |c: char| c.is_alphanumeric() || c == '\u{200c}';
    for (phrase, color) in colors {
        let Some(target) = m.pack_line("gta6", lang, phrase, false) else {
            continue;
        };
        let target = target.trim_matches(|c| !letter(c));
        if target.is_empty() || target == template {
            continue;
        }
        let mut hits = template.match_indices(target).filter(|(i, _)| {
            !template[..*i].ends_with(letter) && !template[*i + target.len()..].starts_with(letter)
        });
        if let Some((i, _)) = hits.next()
            && hits.next().is_none()
        {
            spans.push((i, i + target.len(), color));
        }
    }
    drop(m);
    spans.sort_unstable();
    let mut out = Vec::new();
    let mut pos = 0;
    for (start, end, color) in spans {
        if start < pos {
            continue;
        }
        if pos < start {
            out.push((template[pos..start].into(), None));
        }
        out.push((template[start..end].into(), Some(color.clone())));
        pos = end;
    }
    if pos < template.len() {
        out.push((template[pos..].into(), None));
    }
    out
}

fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    let dx = ((a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0])).max(0.0);
    let dy = ((a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1])).max(0.0);
    dx * dy > 0.4 * (a[2] * a[3]).min(b[2] * b[3])
}

fn lookup(m: &memory::Memory, lang: &str, en: &str, near: bool) -> Option<String> {
    let get = |s: &str| m.pack_line("gta6", lang, s, near).map(str::to_owned);
    get(en)
        .or_else(|| {
            let (name, rest) = en.split_once(':')?;
            if name.split_whitespace().count() > 3 {
                return None;
            }
            let body = get(rest.trim())?;
            Some(match get(name) {
                Some(who) => format!("{who}: {body}"),
                None => body,
            })
        })
        .or_else(|| {
            // A music note or objective marker can be read as a stray character.
            let (marker, rest) = en.split_once(' ')?;
            if !matches!(marker, "O" | "0" | "•" | "♪" | "○") {
                return None;
            }
            get(rest)
        })
}

fn collect(
    memory: &Mutex<memory::Memory>,
    cfg: &Config,
    crop: &Crop,
    words: &[Word],
    out: &mut Vec<Block>,
) {
    // Prefer a complete wrapped pack sentence. If it isn't one entry, read
    // each visual line independently, including short menu labels.
    for paragraphs in [true, false] {
        collect_groups(memory, cfg, crop, words, out, paragraphs);
    }
}

// A controller prompt is often read as "CONTINUE X BACK O". Keep the
// original word boxes, and only split compact rows of navigation labels.
fn prompt_labels(line: &[Word]) -> Vec<&[Word]> {
    let mut labels = Vec::new();
    let mut rest = line;
    while let Some((word, tail)) = rest.split_first() {
        let token = word.text.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        if let Some(second) = tail.first() {
            let pair = format!(
                "{} {}",
                token,
                second
                    .text
                    .trim_matches(|c: char| !c.is_ascii_alphanumeric())
            );
            if matches!(
                pair.to_ascii_uppercase().as_str(),
                "PHOTO STUDIO"
                    | "SET DESTINATION"
                    | "CLOSE MENU"
                    | "ADD MARKER"
                    | "2D VIEW"
                    | "3D VIEW"
            ) {
                labels.push(&rest[..2]);
                rest = &rest[2..];
                continue;
            }
        }
        match token.to_ascii_uppercase().as_str() {
            "CONTINUE" | "BACK" | "SELECT" | "CANCEL" | "CONFIRM" | "NEXT" | "SKIP" | "QUIT"
            | "HELP" | "MAP" | "ACCEPT" | "RETURN" | "APPLY" | "RESET" | "SCROLL" | "EXIT" => {
                labels.push(&rest[..1])
            }
            "" | "X" | "O" | "0" | "A" | "B" | "Y" | "L1" | "R1" | "LB" | "RB" | "R" | "L" => (),
            _ => return Vec::new(),
        }
        rest = tail;
    }
    labels
}

// A game can put two distinct pack entries on the same line, or wrap the
// first across a second row. Prefer an exact complete partition over a fuzzy
// match that silently drops the shorter sentence.
fn paired_translation(m: &memory::Memory, lang: &str, words: &[Word]) -> Option<String> {
    if !(2..=48).contains(&words.len()) {
        return None;
    }
    for (i, pair) in words.windows(2).enumerate() {
        let a = &pair[0];
        let b = &pair[1];
        if !a.text.ends_with(['.', '?', '!', '…']) && a.rect.1.abs_diff(b.rect.1) < a.rect.3 {
            continue;
        }
        let phrase = |slice: &[Word]| {
            slice
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        if let Some(first) = lookup(m, lang, &phrase(&words[..=i]), false)
            && let Some(second) = lookup(m, lang, &phrase(&words[i + 1..]), false)
        {
            let sep = if a.rect.1.abs_diff(b.rect.1) >= a.rect.3 {
                "\n"
            } else {
                " "
            };
            return Some(format!("{first}{sep}{second}"));
        }
    }
    None
}

// Restore the in-game vehicle pictogram omitted by the plain-text pack.
fn help_segments(crop: &Crop, rect: [f64; 4], raw: &str, template: &str) -> Option<Segments> {
    if !template.contains("خودروی شخصی") || !memory::key_of(raw).contains("personal vehicle")
    {
        return None;
    }
    let [x, y, w, h] = rect.map(|v| v as u32);
    let (mut l, mut r, mut t, mut b) = (x + w, 0, y + h, 0);
    for row in y..(y + h).min(crop.h) {
        for col in x..(x + w).min(crop.w) {
            let (red, green, blue) = crop.px(col, row);
            if green > 120 && green - red > 50 && blue - red > 40 {
                l = l.min(col);
                r = r.max(col);
                t = t.min(row);
                b = b.max(row);
            }
        }
    }
    if r < l + 4 || b < t + 3 || r - l > h || b - t > h / 2 {
        return None;
    }
    let icon = ocr::icon_png(crop, (l, t, r - l + 1, b - t + 1), 110)?;
    let marked = template.replacen("خودروی شخصی", "خودروی شخصی {1}", 1);
    Some(memory::fill(&marked, &[icon], &[]))
}

// A card header, an inline icon, or a very short last line can split a
// message. Try adjacent left-aligned lines before accepting lone words.
fn panel_messages(
    m: &memory::Memory,
    lang: &str,
    crop: &Crop,
    words: &[Word],
    out: &mut Vec<Block>,
) {
    let rows = snapshot::group_text(words, false);
    for (i, first) in rows.iter().enumerate() {
        let (x, y, w, h) = first.rect;
        if h == 0 || w < h * 4 || first.words.len() < 2 || out.len() >= 64 {
            continue;
        }
        let mut bottom = y + h;
        let mut right = x + w;
        let mut left = x;
        let mut group = first.words.clone();
        let mut best = None;
        for next in rows.iter().skip(i + 1).take(12) {
            let (nx, ny, nw, nh) = next.rect;
            if ny > bottom + h * 3 / 2 {
                break;
            }
            if nx.abs_diff(x) > h || ny + h / 3 < bottom || nh * 3 < h || nh > h * 2 {
                continue;
            }
            group.extend_from_slice(&next.words);
            bottom = ny + nh;
            right = right.max(nx + nw);
            left = left.min(nx);
            if group.len() < 7 {
                continue;
            }
            if group.len() > 60 {
                break;
            }
            let raw = group
                .iter()
                .map(|&j| words[j].text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let rect = [
                left as f64,
                y as f64,
                (right - left) as f64,
                (bottom - y) as f64,
            ];
            if right > crop.w || bottom > crop.h {
                continue;
            }
            let found = lookup(m, lang, &raw, false).or_else(|| {
                if group.len() < 10 || raw.len() > 256 || (best.is_some() && next.words.len() > 2) {
                    return None;
                }
                lookup(m, lang, &raw, true)
            });
            if let Some(template) = found {
                if template.contains("<c") || template.contains("{1}") {
                    continue;
                }
                let segs = help_segments(crop, rect, &raw, &template)
                    .unwrap_or_else(|| memory::fill(&template, &[], &[]));
                best = Some(Block {
                    en: raw,
                    segs,
                    rect,
                    line_h: h as f64,
                });
            }
        }
        if let Some(block) = best {
            if out
                .iter()
                .any(|b| overlaps(b.rect, block.rect) && !fragment(&block.en, &b.en))
            {
                continue;
            }
            out.retain(|b| !overlaps(b.rect, block.rect));
            out.push(block);
        }
    }
}

fn collect_groups(
    memory: &Mutex<memory::Memory>,
    cfg: &Config,
    crop: &Crop,
    words: &[Word],
    out: &mut Vec<Block>,
    paragraphs: bool,
) {
    if paragraphs && words.len() >= 7 {
        panel_messages(&memory.lock().unwrap(), &cfg.target_lang, crop, words, out);
    }
    let mut previous = None;
    for g in snapshot::group_text(words, paragraphs) {
        if out.len() >= 64 {
            return;
        }
        if paragraphs && g.lines == 1 {
            continue;
        }
        let (x, y, w, h) = g.rect;
        if w == 0 || h == 0 || x + w > crop.w || y + h > crop.h {
            continue;
        }
        let rect = [x as f64, y as f64, w as f64, h as f64];
        let line: Vec<_> = g.words.iter().map(|&i| words[i].clone()).collect();
        // A map pin can be read as O/0. Keep it outside the label's
        // background and use the exact title from the installed pack.
        if !paragraphs
            && line.len() >= 2
            && pager_dot(&line[0])
            && light_panel(crop, rect).is_some()
            && line[1].text.chars().next().is_some_and(char::is_alphabetic)
        {
            collect_groups(memory, cfg, crop, &line[1..], out, false);
            continue;
        }
        // A pager dot above a controller prompt sometimes joins its paragraph.
        // Recompute the prompt bounds without the dot, keeping the button gap.
        let dots = line.iter().take_while(|word| pager_dot(word)).count();
        if dots > 0
            && line.len() > dots + 2
            && matches!(
                line[dots].text.to_ascii_lowercase().as_str(),
                "use" | "press" | "hold"
            )
        {
            collect_groups(memory, cfg, crop, &line[dots..], out, false);
            continue;
        }
        if !paragraphs && line.len() >= 3 && line.len() <= 5 && x > crop.w / 2 && y < crop.h / 2 {
            if let Some(pair) = line.windows(2).find(|p| {
                p[0].text.eq_ignore_ascii_case("map") && p[1].text.eq_ignore_ascii_case("updated")
            }) {
                collect_groups(memory, cfg, crop, pair, out, false);
                continue;
            }
        }
        if !paragraphs && y >= crop.h * 3 / 4 && (2..=16).contains(&line.len()) {
            let labels = prompt_labels(&line);
            if !labels.is_empty() && labels.iter().all(|label| label.len() < line.len()) {
                for label in labels {
                    collect_groups(memory, cfg, crop, label, out, false);
                }
                continue;
            }
        }
        // Controller legends at the lower right often get split by OCR.
        // A short fragment such as SET (from SET DESTINATION) can also
        // exist as a completely unrelated spoken line in the pack.
        if x >= crop.w * 2 / 3
            && y >= crop.h * 3 / 4
            && line.len() == 1
            && line[0]
                .text
                .chars()
                .filter(char::is_ascii_alphabetic)
                .count()
                <= 4
            && prompt_labels(&line).is_empty()
            && light_panel(crop, rect).is_none()
        {
            continue;
        }
        let raw = line
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        // A later OCR pass may recover the start/end that a narrow crop
        // missed. Only a verified longer reading may displace that block.
        let mut replaces = false;
        if out.iter().any(|b| {
            if !overlaps(b.rect, rect) {
                return false;
            }
            replaces = true;
            paragraphs || w as f64 <= b.rect[2] || !fragment(&raw, &b.en)
        }) {
            continue;
        }
        let clean = ocr::clean(&line);
        // A dangling word after a conjunction is part of the previous
        // sentence, not an independent button or reply.
        let continuation = previous.is_some_and(|(px, bottom, lh): (u32, u32, u32)| {
            x.abs_diff(px) <= lh && y >= bottom && y - bottom <= lh && line.len() == 1
        });
        previous = (!paragraphs
            && matches!(
                raw.split_whitespace().last(),
                Some("or" | "and" | "the" | "to" | "a")
            ))
        .then_some((x, y + h, g.line_h));
        if continuation {
            continue;
        }
        if raw.chars().filter(char::is_ascii_alphabetic).count() < 2 {
            continue;
        }
        let key = memory::key_of(&raw);
        let destination = key.starts_with("press ")
            && key.ends_with(" destination")
            && key.split_whitespace().any(|s| s == "set");
        let template = {
            let m = memory.lock().unwrap();
            let exact = if destination {
                lookup(&m, &cfg.target_lang, "Press to set destination", false)
            } else {
                lookup(&m, &cfg.target_lang, &raw, false)
            }
            .or_else(|| {
                // Small two-word place names fall below the normal fuzzy
                // dialogue threshold. Limit corrections to pale cards.
                if key.len() < 12
                    || key.len() > 48
                    || key.split_whitespace().count() != 2
                    || light_panel(crop, rect).is_none()
                {
                    return None;
                }
                lookup(&m, &cfg.target_lang, m.nearest_card_title(&key)?, false)
            })
            .or_else(|| {
                if g.lines == 2 {
                    None
                } else {
                    paired_translation(&m, &cfg.target_lang, &line)
                }
            });
            if replaces && exact.is_none() {
                continue;
            }
            exact
                .or_else(|| {
                    if !paragraphs && raw != clean && raw.len() <= 256 && !raw.is_ascii() {
                        lookup(&m, &cfg.target_lang, &raw, true)
                    } else {
                        None
                    }
                })
                .or_else(|| lookup(&m, &cfg.target_lang, &clean, false))
                .or_else(|| {
                    if clean.len() > 256
                        || (paragraphs
                            && (line.len() < 5
                                || line[..line.len() - 1]
                                    .iter()
                                    .any(|w| w.text.ends_with(['.', '?', '!']))))
                    {
                        return None;
                    }
                    lookup(&m, &cfg.target_lang, &clean, true)
                })
                .or_else(|| {
                    // A damaged first word in a centered subtitle should
                    // not obscure a complete, independently known suffix.
                    if paragraphs
                        || y < crop.h * 2 / 3
                        || line.len() < 5
                        || (x + w / 2).abs_diff(crop.w / 2) > crop.w / 12
                    {
                        return None;
                    }
                    for skip in 1..=2.min(line.len() - 4) {
                        let prefix = &line[..skip];
                        if prefix
                            .iter()
                            .all(|word| ocr::quality(std::slice::from_ref(word)).1 == 0)
                        {
                            continue;
                        }
                        let rest = ocr::clean(&line[skip..]);
                        if let Some(text) = lookup(&m, &cfg.target_lang, &rest, false) {
                            return Some(text);
                        }
                    }
                    None
                })
        };
        let Some(template) = template else {
            continue;
        };
        let Some(tile) = Crop::from_frame(
            &crop.rgba,
            crop.w,
            crop.h,
            rect[0] / crop.w as f64,
            rect[1] / crop.h as f64,
            rect[2] / crop.w as f64,
            rect[3] / crop.h as f64,
        ) else {
            continue;
        };
        // Keep frame coordinates for button detection. A button can extend
        // above and below the letter bounds used for colour sampling.
        let use_button = key.starts_with("use to ") && template.starts_with("با به ");
        let needs_button = destination
            || use_button
            || template.contains("{1}")
            || key.starts_with("press ")
            || key.starts_with("hold ");
        let mut icons = Vec::new();
        if needs_button {
            if use_button && line.len() >= 2 {
                // Low contrast stick symbols can disappear into a bright backdrop.
                // Preserve the actual controller glyph rather than guessing a console.
                let (lx, ly, lw, lh) = line[0].rect;
                let gap = line[1].rect.0.saturating_sub(lx + lw);
                let side = gap.min(lh * 17 / 10);
                let gx = lx + lw + (gap - side) / 2;
                let gy = (ly + lh / 2).saturating_sub(side / 2);
                if gap >= lh * 3 / 4
                    && gap <= lh * 4
                    && gy + side <= crop.h
                    && let Some(png) =
                        crate::game_icons::identify(&crop.into(), (gx, gy, side, side))
                            .and_then(crate::game_icons::data_url)
                            .map(String::from)
                            .or_else(|| ocr::icon_png_plain(crop, (gx, gy, side, side)))
                {
                    icons.push(png);
                }
            }
            if icons.is_empty() {
                icons = ocr::text_with_icons(crop, &line).1;
            }
        }
        let mut local = line;
        for word in &mut local {
            word.rect.0 -= x;
            word.rect.1 -= y;
        }
        let mut colors = ocr::colored_phrases(&tile, &local);
        // Pale pink objectives lose saturation in compressed capture.
        // Only retry on a marked phrase, never tint unmarked text this way.
        if colors.is_empty() && template.contains("<c1>") {
            let mut pink: Vec<_> = tile
                .rgba
                .chunks_exact(4)
                .zip(ocr::outlined_letters(&tile))
                .filter_map(|(p, ink)| ink.then_some(p))
                .filter(|p| {
                    p[0] > 165
                        && p[0].saturating_sub(p[1]) >= 36
                        && p[2].saturating_sub(p[1]) >= 12
                        && p[0] > p[2]
                })
                .collect();
            if pink.len() >= (tile.w as usize * tile.h as usize / 100).max(16) {
                let mid = pink.len() / 2;
                let p = pink.select_nth_unstable_by_key(mid, |p| p[1]).1;
                colors.push((
                    String::new(),
                    format!("#{:02x}{:02x}{:02x}", p[0], p[1], p[2]),
                ));
            }
        }
        let segs = if let Some(segs) = help_segments(crop, rect, &raw, &template) {
            segs
        } else if needs_button {
            let mut marked = template.clone();
            if use_button {
                marked = marked.replacen("با به ", "با {1} به ", 1);
            } else if !marked.contains("{1}") && icons.len() == 1 && marked.contains(" را ") {
                marked = marked.replacen(" را ", " {1} را ", 1);
            }
            // Never paint a blank slot over a button we could not recover.
            if (destination || marked.contains("{1}")) && icons.is_empty() {
                continue;
            }
            if icons
                .iter()
                .enumerate()
                .any(|(i, _)| !marked.contains(&format!("{{{}}}", i + 1)))
            {
                continue;
            }
            memory::fill(&marked, &icons, &colors)
        } else {
            pack_segments(memory, &cfg.target_lang, &raw, &template, &colors)
        };
        if segs.is_empty() {
            continue;
        }
        if replaces {
            out.retain(|b| !overlaps(b.rect, rect));
        }
        out.push(Block {
            en: raw,
            segs,
            rect,
            line_h: g.line_h as f64,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dialogue_grace_starts_at_change_and_resets_on_recovery() {
        let mut missed = HashMap::new();
        let t = Instant::now();
        let mut keep = |ms, same| keep_dialogue(&mut missed, "pack-caption-0", t + Duration::from_millis(ms), same);
        assert!(keep(0, true));
        assert!(keep(5000, false));
        assert!(keep(5800, true));
        assert!(keep(6000, false));
        assert!(keep(6999, false));
        assert!(!keep(7000, false));
        assert!(dialogue_box([0.3, 0.81, 0.4, 0.05], 0.017, 0.09));
        assert!(!dialogue_box([0.3, 0.93, 0.4, 0.025], 0.025, 0.0));
        assert!(!dialogue_box([0.02, 0.2, 0.3, 0.04], 0.023, 0.0));
    }
    #[test]
    fn no_video_on_black_is_not_a_game_menu() {
        let mut crop = Crop { w: 640, h: 360, rgba: vec![0; 640*360*4] };
        let word = |text: &str, x| Word { text: text.into(), rect: (x, 172, 38, 16), line: 0 };
        let mut readings = vec![vec![word("NO", 275)]];
        assert!(!capture_notice(&crop, &readings));
        readings.push(vec![word("Video", 321)]);
        assert!(capture_notice(&crop, &readings));
        crop.rgba.fill(110);
        assert!(!capture_notice(&crop, &readings));
    }
    #[test]
    fn pager_dots_stay_out_of_controller_instruction() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-pager-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(vec![memory::Entry {
                en: "use to open the map".into(),
                ar: "با {1} نقشه رو باز کن".into(),
                source: "reviewed".into(),
            }]),
        );
        let mut crop = Crop {
            w: 400,
            h: 200,
            rgba: vec![0; 400 * 200 * 4],
        };
        let icon = image::load_from_memory(include_bytes!("../../game-icons/ps5/x.png"))
            .unwrap()
            .resize_exact(22, 22, image::imageops::FilterType::Triangle)
            .to_rgba8();
        for (x, y, pixel) in icon.enumerate_pixels() {
            let i = (((y + 166) * 400 + x + 121) * 4) as usize;
            crop.rgba[i..i + 4].copy_from_slice(&pixel.0);
        }
        let words = [
            ("00", 194, 146, 12, 8),
            ("Use", 80, 167, 34, 20),
            ("to", 150, 167, 20, 20),
            ("open", 176, 167, 44, 20),
            ("the", 226, 167, 32, 20),
            ("map", 264, 167, 38, 20),
        ]
        .into_iter()
        .map(|(s, x, y, w, h)| Word {
            text: s.into(),
            rect: (x, y, w, h),
            line: 1,
        })
        .collect::<Vec<_>>();
        let m = Mutex::new(m);
        let cfg = Config {
            target_lang: "fa".into(),
            ..Config::default()
        };
        let mut out = vec![];
        collect_caption(&m, &cfg, &crop, &words, &mut out);
        collect(&m, &cfg, &crop, &words, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rect[1], 167.);
        assert!(
            out[0]
                .segs
                .iter()
                .any(|(_, c)| c.as_deref().is_some_and(|s| s.starts_with("icon:")))
        );
    }

    #[test]
    fn pale_card_typo_only_recovers_a_reviewed_title() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-pin-title-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(vec![memory::Entry {
                en: "recreation area".into(),
                ar: "منطقه تفریحی".into(),
                source: "reviewed".into(),
            }]),
        );
        let words = [("Recreaton", 44, 75), ("Area", 124, 36)].map(|(text, x, w)| Word {
            text: text.into(),
            line: 0,
            rect: (x, 42, w, 15),
        });
        let mut panel = Crop {
            w: 240,
            h: 120,
            rgba: vec![192; 240 * 120 * 4],
        };
        for x in (44..160).step_by(4) {
            for y in 42..57 {
                let i = (y * 240 + x) * 4;
                panel.rgba[i..i + 3].fill(32);
            }
        }
        let memory = Mutex::new(m);
        let cfg = Config {
            target_lang: "fa".into(),
            ..Config::default()
        };
        let mut out = vec![];
        collect(&memory, &cfg, &panel, &words, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].segs[0].0, "منطقه تفریحی");
        panel.rgba.fill(20);
        out.clear();
        collect(&memory, &cfg, &panel, &words, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn phone_labels_are_found_beside_the_pink_pins() {
        let (w, h) = (360, 700);
        let mut rgba = vec![236u8; w * h * 4];
        for y in 0..h as u32 {
            for x in 0..w as u32 {
                let i = ((y * w as u32 + x) * 4) as usize;
                rgba[i] = 231;
                rgba[i + 1] = 236;
                rgba[i + 2] = 229;
            }
        }
        for row in [220u32, 340, 470] {
            for y in row..row + 26 {
                for x in 44..66 {
                    let i = ((y * w as u32 + x) * 4) as usize;
                    rgba[i] = 226;
                    rgba[i + 1] = 95;
                    rgba[i + 2] = 141;
                }
            }
        }
        let phone = Crop {
            w: w as u32,
            h: h as u32,
            rgba,
        };
        let (l, t, lw, lh) = phone_labels(&phone).expect("labels");
        assert!(l >= 66 && l < 80, "{l}");
        assert_eq!(t, 220 - h as u32 / 40);
        assert!(lw >= h as u32 / 3 - 1);
        assert!(lh >= 290);
    }

    #[test]
    fn gameplay_includes_all_help_rows_and_phone_with_capture_padding() {
        let mut cfg = Config::default();
        cfg.shown
            .entry(cfg.profile.clone())
            .or_default()
            .pages
            .insert("roi_mode_game".into(), true);
        cfg.areas = [
            ("roi_game-help", [0.018, 0.17, 0.31, 0.15]),
            ("roi_game-call", [0.7, 0.79, 0.29, 0.19]),
        ]
        .into_iter()
        .map(|(id, [x, y, w, h])| crate::config::Area {
            id: id.into(),
            x,
            y,
            w,
            h,
            enabled: true,
            ..Default::default()
        })
        .collect();
        let regions = selected_regions(&cfg, 0.09, 0.09);
        assert!(includes(&regions, [0.11, 0.37, 0.15, 0.02]));
        assert!(includes(&regions, [0.73, 0.65, 0.1, 0.02]));
        cfg.areas[0].enabled = false;
        cfg.areas[1].x = 0.8;
        let limited = selected_regions(&cfg, 0.09, 0.09);
        assert!(!includes(&limited, [0.11, 0.37, 0.15, 0.02]));
        assert!(!includes(&limited, [0.73, 0.65, 0.1, 0.02]));
    }

    #[test]
    fn combined_mode_keeps_only_selected_regions_across_scenes() {
        let mut cfg = Config::default();
        cfg.areas = ["roi_game-subtitle", "roi_contacts-contacts_body", "roi_settings-settings_all", "screen"]
            .into_iter().enumerate().map(|(i, id)| crate::config::Area {
                id: id.into(), enabled: i != 2, x: i as f64 * 0.25, y: 0., w: 0.2, h: 0.5,
                ..Default::default()
            }).collect();
        cfg.shown.entry(cfg.profile.clone()).or_default().pages.insert("roi_mode_combined".into(), true);
        let regions = selected_regions(&cfg, 0., 0.);
        assert!(includes(&regions, [0., 0., 0.1, 0.1]));
        assert!(includes(&regions, [0.25, 0., 0.1, 0.1]));
        assert!(!includes(&regions, [0.5, 0., 0.1, 0.1]));
        assert!(!includes(&regions, [0.75, 0., 0.1, 0.1]));
    }

    #[test]
    fn region_selection_masks_gaps_and_keeps_capture_padding() {
        let mut cfg = Config::default();
        cfg.areas = vec![crate::config::Area {
            id: "roi_game-help".into(),
            x: 0.,
            y: 0.,
            w: 0.25,
            h: 0.5,
            enabled: true,
            ..Default::default()
        }];
        assert!(selected_regions(&cfg, 0., 0.).is_empty());
        cfg.shown
            .entry(cfg.profile.clone())
            .or_default()
            .pages
            .insert("roi_mode_game".into(), true);
        let mut regions = selected_regions(&cfg, 0.1, 0.1);
        assert!(includes(&regions, [0.15, 0.15, 0.1, 0.1]));
        assert!(!includes(&regions, [0.4, 0.15, 0.1, 0.1]));
        let mut frame = FrameData {
            w: 100,
            h: 100,
            rgba: vec![255; 40000],
            seq: 0,
        };
        mask_regions(&mut frame, &regions);
        assert_eq!(frame.rgba[4 * 2020], 255);
        assert_eq!(frame.rgba[4 * 2004], 0);
        assert_eq!(frame.rgba[4 * 2050], 0);
        assert_eq!(frame.rgba[4 * 7020], 0);
        regions[0].enabled = false;
        assert!(!includes(&regions, [0.15, 0.15, 0.1, 0.1]));
    }
    #[test]
    fn highlight_tracks_the_persian_phrase_not_the_entire_objective() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-highlight-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(vec![memory::Entry {
                en: "hamlet".into(),
                ar: "هملت".into(),
                source: "reviewed".into(),
            }]),
        );
        let m = Mutex::new(m);
        let paint = |en, fa, phrase: &str| {
            pack_segments(&m, "fa", en, fa, &[(phrase.into(), "#ffaa00".into())])
        };
        let expected = vec![
            ("با کال به ".into(), None),
            ("هملت".into(), Some("#ffaa00".into())),
            (" برو".into(), None),
        ];
        assert_eq!(
            paint("Drive to Hamlet with Cal", "با کال به هملت برو", "Hamlet"),
            expected
        );
        assert_eq!(
            paint(
                "Drive to Hamlet with Cal",
                "با کال به <c1>هملت</c1> برو",
                "Harnlet"
            ),
            expected
        );
        assert_eq!(
            paint(
                "Unwanted Attention",
                "جلب توجه ناخواسته",
                "Unwanted Attention"
            )[0]
            .1
            .as_deref(),
            Some("#ffaa00")
        );
        for fa in ["هملت و هملت", "هملتی", "به شهر برو"] {
            assert_eq!(paint("Go to Hamlet", fa, "Hamlet"), vec![(fa.into(), None)]);
        }
    }
    #[test]
    fn caption_fragments_do_not_replace_dialogue_or_hud() {
        let rejected = |en: &str, x, y| {
            let b = Block {
                en: en.into(),
                rect: [x, y, 100., 30.],
                segs: vec![],
                line_h: 30.,
            };
            caption_fragment(&b, &[[480., 890., 960., 30.]], 1920., 1080.)
        };
        assert!(rejected("handle,", 910., 940.));
        assert!(rejected("DE", 850., 1020.));
        assert!(!rejected("Hey!", 910., 980.));
        assert!(!rejected("Back", 1700., 990.));
    }

    #[test]
    fn complete_caption_survives_sentence_break_and_ocr_typo() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-caption-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(vec![memory::Entry {
                en: "we went home early it was already late".into(),
                ar: "زود برگشتیم خانه. دیر شده بود.".into(),
                source: "reviewed".into(),
            }]),
        );
        let mut words = [
            "We", "went", "home", "early.", "It", "was", "alreedy", "late.",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, text)| Word {
            line: (i / 4) as _,
            text: text.into(),
            rect: (100 + (i % 4) as u32 * 50, 165 + (i / 4) as u32 * 20, 45, 12),
        })
        .collect::<Vec<_>>();
        // A HUD row between the two baselines isn't a caption separator.
        words.push(Word {
            text: "Brian".into(),
            line: 2,
            rect: (8, 175, 40, 12),
        });
        let mut out = vec![];
        collect_caption(
            &Mutex::new(m),
            &Config {
                target_lang: "fa".into(),
                ..Config::default()
            },
            &Crop {
                w: 400,
                h: 200,
                rgba: vec![0; 400 * 200 * 4],
            },
            &words,
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rect, [100., 165., 195., 32.]);
    }

    #[test]
    fn wrapped_card_keeps_a_short_final_word_with_its_message() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-card-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(
                [
                    (
                        "tell me if you know what i mean",
                        "اگه منظورم رو می‌فهمی بگو",
                    ),
                    ("mean", "بدجنس"),
                ]
                .into_iter()
                .map(|(en, ar)| memory::Entry {
                    en: en.into(),
                    ar: ar.into(),
                    source: "reviewed".into(),
                })
                .collect(),
            ),
        );
        let crop = Crop {
            w: 400,
            h: 200,
            rgba: vec![192; 400 * 200 * 4],
        };
        let words = "tell me if you know what i mean"
            .split_whitespace()
            .enumerate()
            .map(|(i, s)| Word {
                text: s.into(),
                line: 1,
                rect: (
                    10 + (i % 7) as u32 * 40,
                    30 + (i / 7) as u32 * 26,
                    36,
                    if i == 7 { 11 } else { 18 },
                ),
            })
            .collect::<Vec<_>>();
        let mut out = vec![];
        panel_messages(&m, "fa", &crop, &words, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].segs[0].0, "اگه منظورم رو می‌فهمی بگو");
        assert_eq!(out[0].rect[3], 37.);
        assert!(light_panel(&crop, out[0].rect).is_none());
    }

    #[test]
    fn footer_preserves_multiword_prompts_and_skips_icons() {
        let line: Vec<_> = ["PHOTO", "STUDIO", "□", "SELECT", "X", "BACK", "O"]
            .into_iter()
            .enumerate()
            .map(|(i, text)| Word {
                text: text.into(),
                line: 1,
                rect: (i as u32 * 40, 175, 35, 16),
            })
            .collect();
        let groups = prompt_labels(&line);
        assert_eq!(
            groups
                .iter()
                .map(|g| (g[0].text.as_str(), g.len()))
                .collect::<Vec<_>>(),
            vec![("PHOTO", 2), ("SELECT", 1), ("BACK", 1)]
        );
    }
    #[test]
    fn full_reading_replaces_overlapping_short_match_only_when_verified() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-full-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(
                [("go", "برو"), ("do not go", "نرو")]
                    .into_iter()
                    .map(|(en, ar)| memory::Entry {
                        en: en.into(),
                        ar: ar.into(),
                        source: "reviewed".into(),
                    })
                    .collect(),
            ),
        );
        let m = Mutex::new(m);
        let cfg = Config {
            target_lang: "fa".into(),
            ..Config::default()
        };
        let crop = Crop {
            w: 300,
            h: 100,
            rgba: vec![0; 300 * 100 * 4],
        };
        let mut out = vec![];
        for (text, x, expected) in [
            ("Go", 110, "برو"),
            ("Unlisted go", 40, "برو"),
            ("Do not go", 40, "نرو"),
        ] {
            let word = Word {
                text: text.into(),
                line: 1,
                rect: (x, 30, 140 - x, 18),
            };
            collect(&m, &cfg, &crop, &[word], &mut out);
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].segs[0].0, expected);
        }
    }
    #[test]
    fn misses_expire_even_when_a_fragment_keeps_returning() {
        let mut missed = HashMap::new();
        let now = Instant::now();
        let grace = Duration::from_millis(300);
        assert!(fragment("Hey! We got a runner!", "We got a runner!"));
        assert!(!fragment("Hey! We got a runner!", "Lose the cops"));
        assert!(within_grace(&mut missed, "pack-0", now, grace));
        assert!(within_grace(&mut missed, "pack-0", now + grace / 2, grace));
        assert!(!within_grace(&mut missed, "pack-0", now + grace, grace));
        assert!(within_grace(&mut missed, "pack-1", now + grace, grace));
    }
    #[test]
    fn damaged_caption_recovers_from_pack_without_merging_keys() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-noise-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(vec![memory::Entry {
                en: "hey we got a runner".into(),
                ar: "هی! یکی داره فرار می‌کنه!".into(),
                source: "reviewed".into(),
            }]),
        );
        assert_eq!(
            lookup(&m, "fa", "Wey! WÉ got a runner!", true).as_deref(),
            Some("هی! یکی داره فرار می‌کنه!")
        );
    }
    #[test]
    fn late_page_result_keeps_only_the_unchanged_label() {
        let frame = || Crop {
            w: 100,
            h: 80,
            rgba: vec![0; 100 * 80 * 4],
        };
        let before = frame();
        let mut after = frame();
        after.rgba[100 * 40 * 4..].fill(235);
        assert!(same_text(&before, &after, (5, 5, 50, 16)));
        assert!(!same_text(&before, &after, (5, 50, 50, 16)));
    }

    #[test]
    fn two_entries_in_one_caption_must_both_match() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-pair-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(
                [("find the car", "ماشین را پیدا کن"), ("hurry", "عجله کن")]
                    .into_iter()
                    .map(|(en, ar)| memory::Entry {
                        en: en.into(),
                        ar: ar.into(),
                        source: "reviewed".into(),
                    })
                    .collect(),
            ),
        );
        let mut words = ["Find", "the", "car!", "Hurry!"]
            .into_iter()
            .enumerate()
            .map(|(i, text)| Word {
                text: text.into(),
                line: 1,
                rect: (i as u32 * 40, 20, 35, 16),
            })
            .collect::<Vec<_>>();
        assert_eq!(
            paired_translation(&m, "fa", &words).as_deref(),
            Some("ماشین را پیدا کن عجله کن")
        );
        words[3].text = "Unlisted".into();
        assert!(paired_translation(&m, "fa", &words).is_none());
    }
    #[test]
    fn adjacent_controller_prompts_keep_the_matched_labels_box() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-prompts-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(vec![memory::Entry {
                en: "continue".into(),
                ar: "ادامه".into(),
                source: "reviewed".into(),
            }]),
        );
        let words = [
            ("CONTINUE", 210, 80),
            ("X", 300, 15),
            ("BACK", 326, 40),
            ("O", 375, 15),
        ]
        .into_iter()
        .map(|(text, x, w)| Word {
            text: text.into(),
            line: 1,
            rect: (x, 175, w, 16),
        })
        .collect::<Vec<_>>();
        let mut out = vec![];
        let crop = Crop {
            w: 400,
            h: 200,
            rgba: vec![0; 400 * 200 * 4],
        };
        collect(
            &Mutex::new(m),
            &Config {
                target_lang: "fa".into(),
                ..Config::default()
            },
            &crop,
            &words,
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rect, [210., 175., 80., 16.]);
        assert_eq!(out[0].segs[0].0, "ادامه");
    }
    #[test]
    fn wrapped_message_does_not_translate_only_its_last_word() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-wrap-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(vec![memory::Entry {
                en: "what".into(),
                ar: "چی؟".into(),
                source: "reviewed".into(),
            }]),
        );
        let words = [("Give me a ride or", 10), ("what?", 30), ("What?", 120)]
            .into_iter()
            .map(|(text, y)| Word {
                text: text.into(),
                line: y,
                rect: (280, y, 100, 16),
            })
            .collect::<Vec<_>>();
        let mut out = vec![];
        let crop = Crop {
            w: 400,
            h: 200,
            rgba: vec![0; 400 * 200 * 4],
        };
        collect(
            &Mutex::new(m),
            &Config {
                target_lang: "fa".into(),
                ..Config::default()
            },
            &crop,
            &words,
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rect[1], 120.);
    }

    #[test]
    fn wrapped_sentence_and_independent_rows_keep_their_own_boxes() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-rows-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(
                [
                    ("find the car", "ماشین را پیدا کن"),
                    ("help", "راهنما"),
                    ("exit", "خروج"),
                ]
                .into_iter()
                .map(|(en, ar)| memory::Entry {
                    en: en.into(),
                    ar: ar.into(),
                    source: "reviewed".into(),
                })
                .collect(),
            ),
        );
        let words = [
            ("Find the", 20, 10),
            ("car", 20, 29),
            ("Help", 300, 50),
            ("Exit", 300, 69),
            ("Unlisted", 300, 88),
        ]
        .into_iter()
        .map(|(text, x, y)| Word {
            text: text.into(),
            line: y,
            rect: (x, y, 80, 16),
        })
        .collect::<Vec<_>>();
        let mut out = vec![];
        let crop = Crop {
            w: 400,
            h: 200,
            rgba: vec![0; 400 * 200 * 4],
        };
        collect(
            &Mutex::new(m),
            &Config {
                target_lang: "fa".into(),
                ..Config::default()
            },
            &crop,
            &words,
            &mut out,
        );
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].rect, [20., 10., 80., 35.]);
        assert_eq!(out[1].segs[0].0, "راهنما");
        assert_eq!(out[2].rect, [300., 69., 80., 16.]);
    }

    #[test]
    fn pack_only_ignores_machine_cache_and_wrong_languages() {
        let mut m = memory::Memory::load(
            std::env::temp_dir().join(format!("lp-pack-only-{}", std::process::id())),
            "fa",
        );
        m.set_builtin(
            "fa",
            Arc::new(vec![memory::Entry {
                en: "lose the cops".into(),
                ar: "از دست پلیس خلاص شو".into(),
                source: "reviewed".into(),
            }]),
        );
        m.put("Unknown line", &vec![("متن ماشینی".into(), None)], "local");
        assert!(lookup(&m, "fa", "Unknown line", true).is_none());
        assert!(lookup(&m, "ar", "Lose the cops", true).is_none());
        assert_eq!(
            lookup(&m, "fa", "O Lose the cops", false).as_deref(),
            Some("از دست پلیس خلاص شو")
        );
        m.drop_builtin("fa");
        assert!(lookup(&m, "fa", "Lose the cops", true).is_none());
    }
}
