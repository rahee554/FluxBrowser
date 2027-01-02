//! Pictures of PDF and SVG files for Windows Explorer (OD-052), a thumbnail handler: Explorer shows the first page or the
//! drawing instead of an icon, and puts the mark of the program that opens the file in the corner by itself.
//!
//! Windows loads this into a process of its own (`dllhost.exe`), not into Explorer and not into Flux, and hands it the bytes of
//! the file. It opens no file, no address and no window. The drawing is done by what Windows has: `Windows.Data.Pdf` and
//! Direct2D. What they cannot draw right gets no picture, so the icon stays.
//! Registered by installer/flux.iss.
mod draw;

use std::{
    ffi::c_void,
    sync::atomic::{AtomicI32, Ordering},
    sync::{mpsc, Mutex, OnceLock},
    time::Duration,
};
use windows::{
    core::{implement, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT, PCWSTR},
    Win32::{
        Foundation::{
            CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, E_UNEXPECTED,
            HMODULE, S_FALSE, S_OK,
        },
        Graphics::Gdi::HBITMAP,
        System::Com::{IClassFactory, IClassFactory_Impl, IStream, STREAM_SEEK_SET},
        System::LibraryLoader::{
            GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
            GET_MODULE_HANDLE_EX_FLAG_PIN,
        },
        UI::Shell::{
            IThumbnailProvider, IThumbnailProvider_Impl,
            PropertiesSystem::{IInitializeWithStream, IInitializeWithStream_Impl},
            WTSAT_ARGB, WTSAT_RGB, WTS_ALPHATYPE,
        },
    },
};

/// Never change it: installer/flux.iss registers it.
pub const CLSID: GUID = GUID::from_u128(0x2f5b7c1e_8a43_4d6b_9e17_5c0d1a7be352);
/// A larger file keeps its icon: all of it has to be in memory.
const MAX: usize = 64 << 20;
/// Explorer waits for the answer.
const WAIT: Duration = Duration::from_secs(8);

/// Live objects and locks: the DLL may go when there are none.
static USED: AtomicI32 = AtomicI32::new(0);

struct Alive;
impl Alive {
    fn new() -> Self {
        USED.fetch_add(1, Ordering::SeqCst);
        Alive
    }
}
impl Drop for Alive {
    fn drop(&mut self) {
        USED.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Files that take longer than `WAIT` go on for a while: no more than this many are drawn at once.
const WORKERS: i32 = 4;
static WORKING: AtomicI32 = AtomicI32::new(0);

struct Work;
impl Work {
    fn start() -> Option<Self> {
        let n = WORKING.fetch_add(1, Ordering::SeqCst);
        // Dropped again, and so not counted, when there are enough.
        let work = Work;
        (n < WORKERS).then_some(work)
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        WORKING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Keep this DLL loaded: the end of a drawing thread would otherwise run in code that is gone.
fn stay() -> bool {
    static ONCE: OnceLock<bool> = OnceLock::new();
    *ONCE.get_or_init(|| {
        let mut m = HMODULE::default();
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN;
        // SAFETY: with this flag the "name" is an address inside the module that is meant, here this function's own.
        unsafe { GetModuleHandleExW(flags, PCWSTR(stay as *const () as *const u16), &mut m) }
            .is_ok()
    })
}

#[implement(IThumbnailProvider, IInitializeWithStream)]
struct Picture {
    bytes: Mutex<Option<Vec<u8>>>,
    _alive: Alive,
}

impl IInitializeWithStream_Impl for Picture_Impl {
    fn Initialize(&self, stream: Ref<IStream>, _mode: u32) -> Result<()> {
        let bytes = read(stream.ok()?)?;
        *self.bytes.lock().unwrap_or_else(|e| e.into_inner()) = Some(bytes);
        Ok(())
    }
}

fn read(s: &IStream) -> Result<Vec<u8>> {
    let (mut all, mut part) = (vec![], vec![0u8; 1 << 16]);
    // SAFETY: `s` is the live stream Windows gave for this call. `part` is as long as said and written only during the call,
    // and `n` is a live local.
    unsafe {
        s.Seek(0, STREAM_SEEK_SET, None)?;
        loop {
            let mut n = 0u32;
            s.Read(part.as_mut_ptr().cast(), part.len() as u32, Some(&mut n))
                .ok()?;
            if n == 0 {
                return Ok(all);
            }
            all.extend_from_slice(&part[..(n as usize).min(part.len())]);
            if all.len() > MAX {
                return Err(E_FAIL.into());
            }
        }
    }
}

impl IThumbnailProvider_Impl for Picture_Impl {
    fn GetThumbnail(&self, cx: u32, bmp: *mut HBITMAP, alpha: *mut WTS_ALPHATYPE) -> Result<()> {
        if bmp.is_null() || alpha.is_null() {
            return Err(E_POINTER.into());
        }
        let bytes = self.bytes.lock().unwrap_or_else(|e| e.into_inner()).take();
        let bytes = bytes.ok_or(E_UNEXPECTED)?;
        let p = picture(bytes, cx)?;
        let h = draw::bitmap(&p)?;
        // SAFETY: both pointers were checked and are the caller's out-parameters. The caller owns the bitmap from here on.
        unsafe {
            *bmp = h;
            *alpha = if p.clear { WTSAT_ARGB } else { WTSAT_RGB };
        }
        Ok(())
    }
}

/// On a thread of its own: reading a PDF waits for Windows, and the thread of the caller must go on answering.
pub fn picture(bytes: Vec<u8>, cx: u32) -> Result<draw::Pixels> {
    let (tx, rx) = mpsc::channel();
    let work = Work::start().ok_or(E_FAIL)?;
    if !stay() {
        return Err(E_FAIL.into());
    }
    std::thread::Builder::new()
        .spawn(move || {
            let _work = work;
            let _ = tx.send(draw::any(&bytes, cx.clamp(16, 1024)).map_err(|e| e.code()));
        })
        .map_err(|_| E_FAIL)?;
    Ok(rx.recv_timeout(WAIT).map_err(|_| E_FAIL)??)
}

#[implement(IClassFactory)]
struct Factory {
    _alive: Alive,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if iid.is_null() || out.is_null() {
            return Err(E_POINTER.into());
        }
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let p: IUnknown = Picture {
            bytes: Default::default(),
            _alive: Alive::new(),
        }
        .into();
        // SAFETY: both pointers were checked; `query` writes the interface or null to `out`.
        unsafe { p.query(iid, out).ok() }
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        USED.fetch_add(if lock.as_bool() { 1 } else { -1 }, Ordering::SeqCst);
        Ok(())
    }
}

/// # Safety
/// Called by COM with valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: the pointers were checked, and COM keeps them valid during the call.
    unsafe {
        *out = std::ptr::null_mut();
        if *clsid != CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let f: IUnknown = Factory {
            _alive: Alive::new(),
        }
        .into();
        f.query(iid, out)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if USED.load(Ordering::SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}
