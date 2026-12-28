use std::ffi::{c_char, c_void, CStr};
use std::ptr;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DisplayRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ClientPlacementC {
    pub client_id: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub focused: i32,
    pub occluder_start: u32,
    pub occluder_count: u32,
}

#[repr(C)]
struct XiaraFrameOut {
    pixels: *const u8,
    width: u32,
    height: u32,
    dirty_rects: *const DisplayRect,
    dirty_count: u32,
    should_stop: i32,
    clients: *const ClientPlacementC,
    client_count: u32,
    occluders: *const DisplayRect,
    occluder_count: u32,
    cursor_pixels: *const u8,
    cursor_x: i32,
    cursor_y: i32,
    cursor_w: u32,
    cursor_h: u32,
}

#[repr(C)]
struct XiaraInputEvent {
    kind: u32,
    dx: f64,
    dy: f64,
    button_or_keysym: u32,
    pressed: u32,
    modifiers: u32,
    raw_keycode: u32,
    time_msec: u32,
}

#[repr(C)]
struct XiaraInputResultC {
    should_stop: i32,
    forward_client_id: u32,
    surface_x: f64,
    surface_y: f64,
    focused_client_id: u32,
    close_client_id: u32,
    req_width: i32,
    req_height: i32,
    req_res_change: i32,
}

type FrameCb = extern "C" fn(*mut c_void, u32, u32, *mut XiaraFrameOut);
type InputCb = extern "C" fn(*mut c_void, *const XiaraInputEvent, *mut XiaraInputResultC);
type ClientCb = extern "C" fn(*mut c_void, u32, u32, *const c_char, i32, i32);

extern "C" {
    fn xiara_display_run(
        user_data: *mut c_void,
        on_frame: FrameCb,
        on_input: InputCb,
        on_client: ClientCb,
    ) -> i32;
}

pub enum InputEvent {
    PointerMotion {
        dx: f64,
        dy: f64,
        time_msec: u32,
    },
    PointerMotionAbs {
        x: f64,
        y: f64,
        time_msec: u32,
    },
    PointerButton {
        button: u32,
        pressed: bool,
        time_msec: u32,
    },
    Key {
        keysym: u32,
        raw_keycode: u32,
        pressed: bool,
        modifiers: u32,
        time_msec: u32,
    },
    PointerAxis {
        orientation: u32,
        delta: f64,
        delta_discrete: i32,
        time_msec: u32,
    },
}

#[derive(Debug, Clone, Default)]
pub struct InputResult {
    pub should_stop: bool,
    pub forward_client_id: u32,
    pub surface_x: f64,
    pub surface_y: f64,
    pub focused_client_id: u32,
    pub close_client_id: u32,
    pub req_resolution: Option<(i32, i32)>,
}

#[derive(Debug, Clone)]
pub enum ClientEvent {
    SocketReady(String),
    Mapped {
        client_id: u32,
        title: String,
        width: i32,
        height: i32,
    },
    TitleChanged {
        client_id: u32,
        title: String,
    },
    Unmapped {
        client_id: u32,
    },
}

pub struct CursorSprite {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub struct FrameResult<'a> {
    pub pixels: Option<&'a [u8]>,
    pub dirty_rects: Vec<DisplayRect>,
    pub should_stop: bool,
    pub clients: Vec<ClientPlacementC>,
    pub occluders: Vec<DisplayRect>,
    pub cursor_sprite: Option<CursorSprite>,
}

pub trait DisplayHandler {
    fn on_frame(&mut self, width: usize, height: usize) -> FrameResult<'_>;
    fn on_input(&mut self, event: InputEvent) -> InputResult;
    fn on_client(&mut self, _event: ClientEvent) {}
}

std::thread_local! {
    static LAST_DIRTY: std::cell::RefCell<Vec<DisplayRect>> = const { std::cell::RefCell::new(Vec::new()) };
    static LAST_CLIENTS: std::cell::RefCell<Vec<ClientPlacementC>> = const { std::cell::RefCell::new(Vec::new()) };
    static LAST_OCCLUDERS: std::cell::RefCell<Vec<DisplayRect>> = const { std::cell::RefCell::new(Vec::new()) };
    static LAST_CURSOR: std::cell::RefCell<Option<CursorSprite>> = const { std::cell::RefCell::new(None) };
}

pub fn run_display<H: DisplayHandler>(handler: &mut H) -> Result<(), String> {
    extern "C" fn frame_trampoline<H2: DisplayHandler>(
        user_data: *mut c_void,
        width: u32,
        height: u32,
        out: *mut XiaraFrameOut,
    ) {
        let handler = unsafe { &mut *(user_data as *mut H2) };
        let res = handler.on_frame(width as usize, height as usize);
        let out_ref = unsafe { &mut *out };
        out_ref.width = width;
        out_ref.height = height;
        out_ref.should_stop = if res.should_stop { 1 } else { 0 };
        if let Some(px) = res.pixels {
            out_ref.pixels = px.as_ptr();
            LAST_DIRTY.with(|cell| {
                let mut v = cell.borrow_mut();
                *v = res.dirty_rects;
                out_ref.dirty_rects = v.as_ptr();
                out_ref.dirty_count = v.len() as u32;
            });
        } else {
            out_ref.pixels = ptr::null();
            out_ref.dirty_rects = ptr::null();
            out_ref.dirty_count = 0;
        }
        LAST_CLIENTS.with(|cell| {
            let mut v = cell.borrow_mut();
            *v = res.clients;
            out_ref.clients = if v.is_empty() { ptr::null() } else { v.as_ptr() };
            out_ref.client_count = v.len() as u32;
        });
        LAST_OCCLUDERS.with(|cell| {
            let mut v = cell.borrow_mut();
            *v = res.occluders;
            out_ref.occluders = if v.is_empty() { ptr::null() } else { v.as_ptr() };
            out_ref.occluder_count = v.len() as u32;
        });
        LAST_CURSOR.with(|cell| {
            let mut slot = cell.borrow_mut();
            *slot = res.cursor_sprite;
            if let Some(ref cs) = *slot {
                out_ref.cursor_pixels = cs.pixels.as_ptr();
                out_ref.cursor_x = cs.x;
                out_ref.cursor_y = cs.y;
                out_ref.cursor_w = cs.width;
                out_ref.cursor_h = cs.height;
            } else {
                out_ref.cursor_pixels = ptr::null();
                out_ref.cursor_w = 0;
                out_ref.cursor_h = 0;
            }
        });
    }

    extern "C" fn input_trampoline<H2: DisplayHandler>(
        user_data: *mut c_void,
        ev: *const XiaraInputEvent,
        res_out: *mut XiaraInputResultC,
    ) {
        let handler = unsafe { &mut *(user_data as *mut H2) };
        let e = unsafe { &*ev };
        let mapped = match e.kind {
            0 => InputEvent::PointerMotion {
                dx: e.dx,
                dy: e.dy,
                time_msec: e.time_msec,
            },
            1 => InputEvent::PointerMotionAbs {
                x: e.dx,
                y: e.dy,
                time_msec: e.time_msec,
            },
            2 => InputEvent::PointerButton {
                button: e.button_or_keysym,
                pressed: e.pressed != 0,
                time_msec: e.time_msec,
            },
            4 => InputEvent::PointerAxis {
                orientation: e.button_or_keysym,
                delta: e.dy,
                delta_discrete: e.dx as i32,
                time_msec: e.time_msec,
            },
            _ => InputEvent::Key {
                keysym: e.button_or_keysym,
                raw_keycode: e.raw_keycode,
                pressed: e.pressed != 0,
                modifiers: e.modifiers,
                time_msec: e.time_msec,
            },
        };
        let r = handler.on_input(mapped);
        let out = unsafe { &mut *res_out };
        out.should_stop = if r.should_stop { 1 } else { 0 };
        out.forward_client_id = r.forward_client_id;
        out.surface_x = r.surface_x;
        out.surface_y = r.surface_y;
        out.focused_client_id = r.focused_client_id;
        out.close_client_id = r.close_client_id;
        if let Some((w, h)) = r.req_resolution {
            out.req_width = w;
            out.req_height = h;
            out.req_res_change = 1;
        } else {
            out.req_width = 0;
            out.req_height = 0;
            out.req_res_change = 0;
        }
    }

    extern "C" fn client_trampoline<H2: DisplayHandler>(
        user_data: *mut c_void,
        kind: u32,
        client_id: u32,
        title_ptr: *const c_char,
        w: i32,
        h: i32,
    ) {
        let handler = unsafe { &mut *(user_data as *mut H2) };
        let title = if title_ptr.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(title_ptr).to_string_lossy().into_owned() }
        };
        let ev = match kind {
            0 => ClientEvent::Mapped {
                client_id,
                title,
                width: w,
                height: h,
            },
            1 => ClientEvent::TitleChanged { client_id, title },
            2 => ClientEvent::Unmapped { client_id },
            _ => ClientEvent::SocketReady(title),
        };
        handler.on_client(ev);
    }

    let rc = unsafe {
        xiara_display_run(
            (handler as *mut H) as *mut c_void,
            frame_trampoline::<H>,
            input_trampoline::<H>,
            client_trampoline::<H>,
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("wlroots display loop failed with code {rc}"))
    }
}
