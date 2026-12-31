use std::ffi::{c_char, c_double, c_int, c_uint, c_ulong, c_void};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::thread;

const BLOCK: usize = 4;
const TILE: usize = 8;
const REACH: i32 = 12;
const SAME: f32 = 2.5;
const STILL: f32 = 7.0;
const MOVING: f32 = 16.0;
// Outlines flicker harder the stronger they are, so they are allowed more.
const STILL_EDGE: f32 = 0.05;
const MOVING_EDGE: f32 = 0.15;
const MAX_AGE: f32 = 9.0;
const DOUBT: f32 = 7.0;
const THREADS: usize = 16;
// How much better a move has to match than standing still, stricter where nothing moved before.
const CALM: f32 = 0.3;
const RESTLESS: f32 = 0.9;
const STEP: f32 = 0.6;

type Move = (i32, i32);

struct Steady {
    width: usize,
    height: usize,
    cols: usize,
    rows: usize,
    past: Vec<[f32; 3]>,
    next: Vec<[f32; 3]>,
    light: Vec<f32>,
    light_past: Vec<f32>,
    half: Vec<f32>,
    half_past: Vec<f32>,
    moves: Vec<Move>,
    age: Vec<f32>,
    change: Vec<f32>,
    contrast: Vec<f32>,
    blend: Vec<f32>,
    started: bool,
    camera: Option<Camera>,
}

fn luma(p: [f32; 3]) -> f32 {
    0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]
}

fn rgb(p: u32) -> [f32; 3] {
    let b = p.to_ne_bytes();
    [b[0] as f32, b[1] as f32, b[2] as f32]
}

fn median(mut v: [f32; 9]) -> f32 {
    for (a, b) in [
        (1, 2), (4, 5), (7, 8), (0, 1), (3, 4), (6, 7), (1, 2), (4, 5), (7, 8), (0, 3),
        (5, 8), (4, 7), (3, 6), (1, 4), (2, 5), (4, 7), (4, 2), (6, 4), (4, 2),
    ] {
        let (low, high) = (v[a].min(v[b]), v[a].max(v[b]));
        v[a] = low;
        v[b] = high;
    }
    v[4]
}

struct Picture<'a> {
    now: &'a [f32],
    past: &'a [f32],
    width: i32,
    height: i32,
}

impl Picture<'_> {
    fn mismatch(&self, x: i32, y: i32, area: i32, m: Move) -> f32 {
        let (px, py) = (x + m.0, y + m.1);
        if px < 0 || py < 0 || px + area > self.width || py + area > self.height {
            return f32::MAX;
        }
        let mut sum = 0.0;
        for row in 0..area {
            let a = ((y + row) * self.width + x) as usize;
            let b = ((py + row) * self.width + px) as usize;
            let (a, b) = (&self.now[a..a + area as usize], &self.past[b..b + area as usize]);
            sum += a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>();
        }
        sum / (area * area) as f32
    }

    // The corner of the area to compare, a tile with half a tile around it.
    fn corner(&self, x: usize, y: usize, tile: i32) -> (i32, i32) {
        (
            (x as i32 - tile / 2).clamp(0, (self.width - 2 * tile).max(0)),
            (y as i32 - tile / 2).clamp(0, (self.height - 2 * tile).max(0)),
        )
    }
}

fn around(m: Move, step: i32) -> [Move; 8] {
    [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)].map(|(dx, dy)| (m.0 + dx * step, m.1 + dy * step))
}

// Finds the way at half size, where there is less flicker, then the exact pixel at full size.
fn follow(half: &Picture, full: &Picture, x: usize, y: usize, hints: &[Move]) -> Move {
    let tile = TILE as i32 / 2;
    let (hx, hy) = half.corner(x / 2, y / 2, tile);
    let stay = half.mismatch(hx, hy, 2 * tile, (0, 0));
    if stay < SAME {
        return (0, 0);
    }
    let calm = hints.iter().all(|m| *m == (0, 0));
    let (mut best, mut least) = ((0, 0), stay * if calm { CALM } else { RESTLESS });
    let mut attempt = |m: Move, best: &mut Move| {
        if m.0.abs() <= REACH && m.1.abs() <= REACH {
            let miss = half.mismatch(hx, hy, 2 * tile, m);
            if miss < least {
                least = miss;
                *best = m;
            }
        }
    };
    for hint in hints {
        attempt((hint.0 / 2, hint.1 / 2), &mut best);
    }
    for step in [6, 3, 2, 1, 1] {
        for m in around(best, step) {
            attempt(m, &mut best);
        }
    }
    let (fx, fy) = full.corner(x, y, tile * 2);
    let rough = (best.0 * 2, best.1 * 2);
    let sure = match rough {
        (0, 0) if calm => STEP,
        (0, 0) => RESTLESS,
        _ => 1.0,
    };
    let mut least = sure * full.mismatch(fx, fy, 4 * tile, rough);
    let mut exact = rough;
    for m in around(rough, 1) {
        let miss = full.mismatch(fx, fy, 4 * tile, m);
        if miss < least {
            least = miss;
            exact = m;
        }
    }
    exact
}

fn halve(light: &[f32], width: usize, half: &mut [f32]) {
    let across = width / 2;
    let share = (half.len() / across).div_ceil(THREADS) * across;
    thread::scope(|s| {
        for (n, part) in half.chunks_mut(share).enumerate() {
            s.spawn(move || {
                for (i, h) in part.iter_mut().enumerate() {
                    let at = (n * share + i) / across * 2 * width + i % across * 2;
                    *h = (light[at] + light[at + 1] + light[at + width] + light[at + width + 1]) / 4.0;
                }
            });
        }
    });
}

impl Steady {
    fn new(width: usize, height: usize) -> Self {
        let (cols, rows) = (width.div_ceil(BLOCK), height.div_ceil(BLOCK));
        let tiles = width.div_ceil(TILE) * height.div_ceil(TILE);
        Steady {
            width,
            height,
            cols,
            rows,
            past: vec![[0.0; 3]; width * height],
            next: vec![[0.0; 3]; width * height],
            light: vec![0.0; width * height],
            light_past: vec![0.0; width * height],
            half: vec![0.0; (width / 2) * (height / 2)],
            half_past: vec![0.0; (width / 2) * (height / 2)],
            moves: vec![(0, 0); tiles],
            age: vec![0.0; cols * rows],
            change: vec![0.0; cols * rows],
            contrast: vec![0.0; cols * rows],
            blend: vec![1.0; cols * rows],
            started: false,
            camera: Camera::open(),
        }
    }

    fn update(&mut self, input: &[u32], output: &mut [u32]) {
        let (width, height, cols, rows) = (self.width, self.height, self.cols, self.rows);
        let across = width.div_ceil(TILE);
        // Whole tiles for every thread.
        let share = height.div_ceil(TILE).div_ceil(THREADS) * TILE;

        thread::scope(|s| {
            for (light, input) in self.light.chunks_mut(share * width).zip(input.chunks(share * width)) {
                s.spawn(move || {
                    for (l, p) in light.iter_mut().zip(input) {
                        *l = luma(rgb(*p));
                    }
                });
            }
        });
        if let Some(camera) = &mut self.camera {
            camera.adjust(&self.light);
        }
        if !self.started {
            for (past, p) in self.past.iter_mut().zip(input) {
                *past = rgb(*p);
            }
            self.light_past.copy_from_slice(&self.light);
            output.copy_from_slice(input);
            self.started = true;
            return;
        }

        halve(&self.light, width, &mut self.half);
        halve(&self.light_past, width, &mut self.half_past);
        let before = self.moves.clone();
        let half = Picture {
            now: &self.half,
            past: &self.half_past,
            width: width as i32 / 2,
            height: height as i32 / 2,
        };
        let full = Picture {
            now: &self.light,
            past: &self.light_past,
            width: width as i32,
            height: height as i32,
        };
        thread::scope(|s| {
            for (n, part) in self.moves.chunks_mut(share / TILE * across).enumerate() {
                let (half, full, before) = (&half, &full, &before);
                s.spawn(move || {
                    for (i, m) in part.iter_mut().enumerate() {
                        let at = n * share / TILE * across + i;
                        let hints = [
                            before[at],
                            before[at.saturating_sub(1)],
                            before[(at + 1).min(before.len() - 1)],
                            before[at.saturating_sub(across)],
                            before[(at + across).min(before.len() - 1)],
                        ];
                        *m = follow(half, full, at % across * TILE, at / across * TILE, &hints);
                    }
                });
            }
        });

        // Flicker has both signs and cancels out inside a block, real change does not.
        let (light, light_past, moves) = (&self.light, &self.light_past, &self.moves);
        let source = |x: usize, y: usize, m: Move| {
            let sx = (x as i32 + m.0).clamp(0, width as i32 - 1) as usize;
            let sy = (y as i32 + m.1).clamp(0, height as i32 - 1) as usize;
            sy * width + sx
        };
        thread::scope(|s| {
            let size = share / BLOCK * cols;
            let parts = self.change.chunks_mut(size).zip(self.contrast.chunks_mut(size));
            for (n, (change, contrast)) in parts.enumerate() {
                s.spawn(move || {
                    for (i, (change, contrast)) in change.iter_mut().zip(contrast).enumerate() {
                        let (top, left) = (n * share + i / cols * BLOCK, i % cols * BLOCK);
                        let (bottom, right) = ((top + BLOCK).min(height), (left + BLOCK).min(width));
                        let m = moves[top / TILE * across + left / TILE];
                        let (mut sum, mut low, mut high) = (0.0, 255.0f32, 0.0f32);
                        for y in top..bottom {
                            for x in left..right {
                                let was = light_past[source(x, y, m)];
                                sum += light[y * width + x] - was;
                                low = low.min(was);
                                high = high.max(was);
                            }
                        }
                        *change = sum.abs() / ((bottom - top) * (right - left)) as f32;
                        *contrast = high - low;
                    }
                });
            }
        });

        let aged = self.age.clone();
        for row in 0..rows {
            for col in 0..cols {
                let (mut most, mut edge) = (0.0f32, 0.0f32);
                for r in row.saturating_sub(1)..(row + 2).min(rows) {
                    for c in col.saturating_sub(1)..(col + 2).min(cols) {
                        most = most.max(self.change[r * cols + c]);
                        edge = edge.max(self.contrast[r * cols + c]);
                    }
                }
                let (still, moving) = (STILL + STILL_EDGE * edge, MOVING + MOVING_EDGE * edge);
                let moving = ((most - still) / (moving - still)).clamp(0.0, 1.0);
                let m = self.moves[row * BLOCK / TILE * across + col * BLOCK / TILE];
                let r = (row as i32 + m.1 / BLOCK as i32).clamp(0, rows as i32 - 1) as usize;
                let c = (col as i32 + m.0 / BLOCK as i32).clamp(0, cols as i32 - 1) as usize;
                let at = row * cols + col;
                self.age[at] = ((aged[r * cols + c] + 1.0) * (1.0 - moving)).min(MAX_AGE);
                self.blend[at] = 1.0 / (self.age[at] + 1.0);
            }
        }

        let (blend, past, change) = (&self.blend, &self.past, &self.change);
        thread::scope(|s| {
            let size = share * width;
            let parts = self.next.chunks_mut(size).zip(output.chunks_mut(size));
            for (n, (next, out)) in parts.enumerate() {
                s.spawn(move || {
                    for (i, (next, out)) in next.iter_mut().zip(out).enumerate() {
                        let (y, x) = (n * share + i / width, i % width);
                        let fy = ((y as f32 + 0.5) / BLOCK as f32 - 0.5).max(0.0);
                        let fx = ((x as f32 + 0.5) / BLOCK as f32 - 0.5).max(0.0);
                        let (r, c) = (fy as usize, fx as usize);
                        let (dy, dx) = (fy - r as f32, fx - c as f32);
                        let (r2, c2) = ((r + 1).min(rows - 1), (c + 1).min(cols - 1));
                        let upper = blend[r * cols + c] * (1.0 - dx) + blend[r * cols + c2] * dx;
                        let lower = blend[r2 * cols + c] * (1.0 - dx) + blend[r2 * cols + c2] * dx;
                        let k = upper * (1.0 - dy) + lower * dy;

                        let m = moves[y / TILE * across + x / TILE];
                        let mut was = past[source(x, y, m)];
                        let p = input[y * width + x];
                        let mut now = rgb(p);
                        let inside = x > 0 && y > 0 && x + 1 < width && y + 1 < height;
                        let near = |j: usize| rgb(input[(y + j / 3 - 1) * width + x + j % 3 - 1]);
                        // Older pixels that fit nothing around here are a trail.
                        if inside && (m != (0, 0) || change[y / BLOCK * cols + x / BLOCK] > DOUBT) {
                            let (mut low, mut high) = ([255.0f32; 3], [0.0f32; 3]);
                            for j in 0..9 {
                                let p = near(j);
                                for ch in 0..3 {
                                    low[ch] = low[ch].min(p[ch]);
                                    high[ch] = high[ch].max(p[ch]);
                                }
                            }
                            for ch in 0..3 {
                                was[ch] = was[ch].clamp(low[ch], high[ch]);
                            }
                        }
                        // Nothing older to blend with, so take the dots out inside the frame.
                        let clean = ((k - 0.2) / 0.3).clamp(0.0, 1.0);
                        if clean > 0.0 && inside {
                            let near: [[f32; 3]; 9] = std::array::from_fn(near);
                            for ch in 0..3 {
                                now[ch] += clean * (median(near.map(|p| p[ch])) - now[ch]);
                            }
                        }
                        let mut bytes = p.to_ne_bytes();
                        for ch in 0..3 {
                            next[ch] = was[ch] + k * (now[ch] - was[ch]);
                            bytes[ch] = (next[ch] + 0.5) as u8;
                        }
                        *out = u32::from_ne_bytes(bytes);
                    }
                });
            }
        });
        std::mem::swap(&mut self.past, &mut self.next);
        thread::scope(|s| {
            for (light, past) in self.light_past.chunks_mut(share * width).zip(self.past.chunks(share * width)) {
                s.spawn(move || {
                    for (l, p) in light.iter_mut().zip(past) {
                        *l = luma(*p);
                    }
                });
            }
        });
    }
}

// Exposure in 0.1 ms and gain, darkest room last. Never over 33 ms, or the webcam drops frames.
// Whole parts of 8.3 ms keep lamps on 60 Hz from flickering.
const STEPS: [(i32, i32); 14] = [
    (10, 0), (20, 0), (40, 0), (83, 0), (167, 0), (250, 0), (330, 0),
    (330, 8), (330, 16), (330, 24), (330, 32), (330, 40), (330, 50), (330, 60),
];
const TOO_DARK: f32 = 98.0;
const TOO_BRIGHT: f32 = 142.0;
const CHECK_EVERY: u32 = 15;

struct Camera {
    device: File,
    step: usize,
    frames: u32,
}

impl Camera {
    fn open() -> Option<Self> {
        let device = File::options().read(true).write(true).open(std::env::var_os("STEADY_CAMERA")?).ok()?;
        let camera = Camera { device, step: 6, frames: 0 };
        camera.set(EXPOSURE_AUTO, 1);
        camera.apply();
        Some(camera)
    }

    fn set(&self, id: u32, value: i32) {
        let mut control = Control { id, value };
        unsafe { ioctl(self.device.as_raw_fd(), VIDIOC_S_CTRL, &mut control) };
    }

    fn apply(&self) {
        let (exposure, gain) = STEPS[self.step];
        self.set(EXPOSURE_ABSOLUTE, exposure);
        self.set(GAIN, gain);
    }

    fn adjust(&mut self, light: &[f32]) {
        self.frames += 1;
        if self.frames % CHECK_EVERY != 0 {
            return;
        }
        let average = light.iter().step_by(97).sum::<f32>() / light.len().div_ceil(97) as f32;
        let step = match average {
            a if a < TOO_DARK => (self.step + 1).min(STEPS.len() - 1),
            a if a > TOO_BRIGHT => self.step.saturating_sub(1),
            _ => self.step,
        };
        if step != self.step {
            self.step = step;
            self.apply();
        }
    }
}

// From https://github.com/torvalds/linux/blob/master/include/uapi/linux/v4l2-controls.h and videodev2.h
#[repr(C)]
struct Control {
    id: u32,
    value: i32,
}

const VIDIOC_S_CTRL: c_ulong = 0xC008_561C;
const GAIN: u32 = 0x0098_0913;
const EXPOSURE_AUTO: u32 = 0x009A_0901;
const EXPOSURE_ABSOLUTE: u32 = 0x009A_0902;

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, control: *mut Control) -> c_int;
}

// Layout from https://github.com/dyne/frei0r/blob/master/include/frei0r.h
#[repr(C)]
pub struct PluginInfo {
    name: *const c_char,
    author: *const c_char,
    plugin_type: c_int,
    color_model: c_int,
    frei0r_version: c_int,
    major_version: c_int,
    minor_version: c_int,
    num_params: c_int,
    explanation: *const c_char,
}

#[unsafe(no_mangle)]
pub extern "C" fn f0r_init() -> c_int {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn f0r_deinit() {}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn f0r_get_plugin_info(info: *mut PluginInfo) {
    unsafe {
        *info = PluginInfo {
            name: c"steady".as_ptr(),
            author: c"Chrome".as_ptr(),
            plugin_type: 0,
            color_model: 1,
            frei0r_version: 1,
            major_version: 1,
            minor_version: 0,
            num_params: 0,
            explanation: c"Removes flicker and follows movement".as_ptr(),
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn f0r_get_param_info(_info: *mut c_void, _index: c_int) {}

#[unsafe(no_mangle)]
pub extern "C" fn f0r_set_param_value(_: *mut c_void, _: *mut c_void, _: c_int) {}

#[unsafe(no_mangle)]
pub extern "C" fn f0r_get_param_value(_: *mut c_void, _: *mut c_void, _: c_int) {}

#[unsafe(no_mangle)]
pub extern "C" fn f0r_construct(width: c_uint, height: c_uint) -> *mut c_void {
    Box::into_raw(Box::new(Steady::new(width as usize, height as usize))).cast()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn f0r_destruct(instance: *mut c_void) {
    drop(unsafe { Box::from_raw(instance.cast::<Steady>()) });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn f0r_update(instance: *mut c_void, _time: c_double, input: *const u32, output: *mut u32) {
    unsafe {
        let steady = &mut *instance.cast::<Steady>();
        let size = steady.width * steady.height;
        steady.update(std::slice::from_raw_parts(input, size), std::slice::from_raw_parts_mut(output, size));
    }
}
