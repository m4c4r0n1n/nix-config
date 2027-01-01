// Makes the OBS picture exactly as big as what is shared, so a recording has no empty space around it.
// A locked source is left alone. The size cannot change while something is being recorded, so a share that
// changes size then is fitted into the picture and the size follows when the recording ends.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

const FINISHED_LOADING: c_int = 26;
const EXIT: c_int = 17;
const TASK_UI: c_int = 0;
const ALIGN_TOP_LEFT: u32 = 1 | 4;
const BOUNDS_NONE: c_int = 0;
const BOUNDS_SCALE_INNER: c_int = 2;
const CHECK_EVERY_MS: u32 = 250;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Vec2 {
    x: f32,
    y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Transform {
    pos: Vec2,
    rot: f32,
    scale: Vec2,
    alignment: u32,
    bounds_type: c_int,
    bounds_alignment: u32,
    bounds: Vec2,
    crop_to_bounds: bool,
}

#[repr(C)]
#[derive(Default)]
struct Crop {
    left: c_int,
    top: c_int,
    right: c_int,
    bottom: c_int,
}

#[repr(C)]
struct VideoInfo {
    graphics_module: *const c_char,
    fps_num: u32,
    fps_den: u32,
    base_width: u32,
    base_height: u32,
    output_width: u32,
    output_height: u32,
    output_format: c_int,
    adapter: u32,
    gpu_conversion: bool,
    colorspace: c_int,
    range: c_int,
    scale_type: c_int,
}

#[link(name = "obs")]
unsafe extern "C" {
    fn obs_add_tick_callback(tick: extern "C" fn(*mut c_void, f32), param: *mut c_void);
    fn obs_remove_tick_callback(tick: extern "C" fn(*mut c_void, f32), param: *mut c_void);
    fn obs_queue_task(kind: c_int, task: extern "C" fn(*mut c_void), param: *mut c_void, wait: bool);
    fn obs_video_active() -> bool;
    fn obs_get_video_info(info: *mut VideoInfo) -> bool;
    fn obs_scene_from_source(source: *const c_void) -> *mut c_void;
    fn obs_scene_enum_items(
        scene: *mut c_void,
        each: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> bool,
        param: *mut c_void,
    );
    fn obs_source_get_unversioned_id(source: *const c_void) -> *const c_char;
    fn obs_source_get_width(source: *mut c_void) -> u32;
    fn obs_source_get_height(source: *mut c_void) -> u32;
    fn obs_source_release(source: *mut c_void);
    fn obs_sceneitem_addref(item: *mut c_void);
    fn obs_sceneitem_release(item: *mut c_void);
    fn obs_sceneitem_get_source(item: *const c_void) -> *mut c_void;
    fn obs_sceneitem_visible(item: *const c_void) -> bool;
    fn obs_sceneitem_locked(item: *const c_void) -> bool;
    fn obs_sceneitem_get_crop(item: *const c_void, crop: *mut Crop);
    fn obs_sceneitem_get_info2(item: *const c_void, info: *mut Transform);
    fn obs_sceneitem_set_info2(item: *mut c_void, info: *const Transform);
    fn config_get_uint(config: *mut c_void, section: *const c_char, name: *const c_char) -> u64;
    fn config_set_uint(config: *mut c_void, section: *const c_char, name: *const c_char, value: u64);
    fn config_save_safe(config: *mut c_void, temp: *const c_char, backup: *const c_char) -> c_int;
}

#[link(name = "obs-frontend-api")]
unsafe extern "C" {
    fn obs_frontend_add_event_callback(event: extern "C" fn(c_int, *mut c_void), param: *mut c_void);
    fn obs_frontend_get_current_scene() -> *mut c_void;
    fn obs_frontend_get_profile_config() -> *mut c_void;
    fn obs_frontend_reset_video();
}

type Size = (u32, u32);

struct State {
    seen: Size,
    refused: Size,
}

static STATE: Mutex<State> = Mutex::new(State { seen: (0, 0), refused: (0, 0) });
static RUNNING: AtomicBool = AtomicBool::new(false);
static QUEUED: AtomicBool = AtomicBool::new(false);
static WAITED_MS: AtomicU32 = AtomicU32::new(0);

extern "C" fn on_event(event: c_int, _: *mut c_void) {
    unsafe {
        match event {
            FINISHED_LOADING if !RUNNING.swap(true, Relaxed) => obs_add_tick_callback(on_tick, ptr::null_mut()),
            EXIT if RUNNING.swap(false, Relaxed) => obs_remove_tick_callback(on_tick, ptr::null_mut()),
            _ => {}
        }
    }
}

extern "C" fn on_tick(_: *mut c_void, seconds: f32) {
    let waited = WAITED_MS.fetch_add((seconds * 1000.0) as u32, Relaxed);
    if waited < CHECK_EVERY_MS || QUEUED.swap(true, Relaxed) {
        return;
    }
    WAITED_MS.store(0, Relaxed);
    // Changing the size stops the thread this runs on, so it has to happen on the window's own thread.
    unsafe { obs_queue_task(TASK_UI, check, ptr::null_mut(), false) };
}

extern "C" fn check(_: *mut c_void) {
    QUEUED.store(false, Relaxed);
    if !RUNNING.load(Relaxed) {
        return;
    }
    unsafe {
        let scene = obs_frontend_get_current_scene();
        if scene.is_null() {
            return;
        }
        let mut shared: *mut c_void = ptr::null_mut();
        obs_scene_enum_items(obs_scene_from_source(scene), keep_topmost_share, (&raw mut shared).cast());
        if !shared.is_null() {
            if !obs_sceneitem_locked(shared) {
                fit(shared);
            }
            obs_sceneitem_release(shared);
        }
        obs_source_release(scene);
    }
}

extern "C" fn keep_topmost_share(_: *mut c_void, item: *mut c_void, found: *mut c_void) -> bool {
    unsafe {
        let id = obs_source_get_unversioned_id(obs_sceneitem_get_source(item));
        if id.is_null() || !obs_sceneitem_visible(item) {
            return true;
        }
        let id = CStr::from_ptr(id).to_bytes();
        if id.starts_with(b"pipewire-") && id.ends_with(b"-capture-source") {
            let found = found.cast::<*mut c_void>();
            if !(*found).is_null() {
                obs_sceneitem_release(*found);
            }
            obs_sceneitem_addref(item);
            *found = item;
        }
    }
    true
}

unsafe fn fit(item: *mut c_void) {
    unsafe {
        let source = obs_sceneitem_get_source(item);
        let mut crop = Crop::default();
        obs_sceneitem_get_crop(item, &mut crop);
        let width = i64::from(obs_source_get_width(source)) - i64::from(crop.left) - i64::from(crop.right);
        let height = i64::from(obs_source_get_height(source)) - i64::from(crop.top) - i64::from(crop.bottom);
        if width < 32 || height < 32 {
            return;
        }

        let Ok(mut state) = STATE.lock() else { return };
        let seen = (width as u32, height as u32);
        if state.seen != seen {
            // A window that is being resized settles first.
            state.seen = seen;
            return;
        }

        // Videos only come in these steps. The last few pixels are cut, scaling them would blur the picture.
        let wanted = (seen.0 & !3, seen.1 & !1);
        if !obs_video_active() && state.refused != wanted && !resize(wanted) {
            state.refused = wanted;
        }
        if let Some(canvas) = canvas() {
            place(item, canvas == wanted, canvas);
        }
    }
}

unsafe fn canvas() -> Option<Size> {
    let mut info = std::mem::MaybeUninit::<VideoInfo>::zeroed();
    unsafe {
        obs_get_video_info(info.as_mut_ptr()).then(|| {
            let info = info.assume_init();
            (info.base_width, info.base_height)
        })
    }
}

unsafe fn resize((width, height): Size) -> bool {
    let fields = [(c"BaseCX", width), (c"BaseCY", height), (c"OutputCX", width), (c"OutputCY", height)];
    let video = c"Video".as_ptr();
    unsafe {
        let config = obs_frontend_get_profile_config();
        if config.is_null() {
            return false;
        }
        let before = fields.map(|(name, _)| config_get_uint(config, video, name.as_ptr()));
        if before == fields.map(|(_, value)| u64::from(value)) {
            return true;
        }
        for (name, value) in fields {
            config_set_uint(config, video, name.as_ptr(), value.into());
        }
        obs_frontend_reset_video();
        let resized = canvas() == Some((width, height));
        if !resized {
            for ((name, _), value) in fields.into_iter().zip(before) {
                config_set_uint(config, video, name.as_ptr(), value);
            }
            obs_frontend_reset_video();
        }
        config_save_safe(config, c"tmp".as_ptr(), ptr::null());
        resized
    }
}

unsafe fn place(item: *mut c_void, exact: bool, canvas: Size) {
    unsafe {
        let mut now = Transform::default();
        obs_sceneitem_get_info2(item, &mut now);
        let bounds = if exact { now.bounds } else { Vec2 { x: canvas.0 as f32, y: canvas.1 as f32 } };
        let wanted = Transform {
            pos: Vec2::default(),
            rot: 0.0,
            scale: if exact { Vec2 { x: 1.0, y: 1.0 } } else { now.scale },
            alignment: ALIGN_TOP_LEFT,
            bounds_type: if exact { BOUNDS_NONE } else { BOUNDS_SCALE_INNER },
            bounds_alignment: 0,
            bounds,
            crop_to_bounds: false,
        };
        if differs(&now, &wanted) {
            obs_sceneitem_set_info2(item, &wanted);
        }
    }
}

fn differs(a: &Transform, b: &Transform) -> bool {
    let near = |a: Vec2, b: Vec2, by: f32| (a.x - b.x).abs() < by && (a.y - b.y).abs() < by;
    a.alignment != b.alignment
        || a.bounds_type != b.bounds_type
        || a.bounds_alignment != b.bounds_alignment
        || a.crop_to_bounds != b.crop_to_bounds
        || a.rot != b.rot
        || !near(a.pos, b.pos, 0.01)
        || !near(a.scale, b.scale, 0.0001)
        || !near(a.bounds, b.bounds, 0.01)
}

#[unsafe(no_mangle)]
extern "C" fn obs_module_set_pointer(_: *mut c_void) {}

#[unsafe(no_mangle)]
extern "C" fn obs_module_ver() -> u32 {
    32 << 24
}

#[unsafe(no_mangle)]
extern "C" fn obs_module_load() -> bool {
    unsafe { obs_frontend_add_event_callback(on_event, ptr::null_mut()) };
    true
}
