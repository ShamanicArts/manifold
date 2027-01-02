//! Wry in the host's NSView/HWND, with the same native creator protocol as Linux.
use crate::{NativeTimer, agent::AgentBridge};
use raw_window_handle::{HasWindowHandle, RawWindowHandle, WindowHandle};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    thread::{self, ThreadId},
};
#[cfg(target_os = "macos")]
use std::{ffi::c_void, ptr::NonNull};
use wry::{WebView, WebViewBuilder};

struct Parent(usize);
impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, raw_window_handle::HandleError> {
        #[cfg(target_os = "macos")]
        let raw = RawWindowHandle::AppKit(raw_window_handle::AppKitWindowHandle::new(
            NonNull::new(self.0 as *mut c_void)
                .ok_or(raw_window_handle::HandleError::Unavailable)?,
        ));
        #[cfg(target_os = "windows")]
        let raw = RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(
            std::num::NonZeroIsize::new(self.0 as isize)
                .ok_or(raw_window_handle::HandleError::Unavailable)?,
        ));
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}
// WebView2 owns the DOM drop target. Wry initializes COM, but OLE drag/drop
// also needs OleInitialize on the HWND thread. Balance S_FALSE as well as S_OK.
#[cfg(target_os = "windows")]
struct OleSession(bool);

#[cfg(target_os = "windows")]
impl Drop for OleSession {
    fn drop(&mut self) {
        if self.0 {
            unsafe { windows_sys::Win32::System::Ole::OleUninitialize() };
        }
    }
}

struct Embedded {
    webview: WebView,
    receiver: Rc<RefCell<crate::inbox::Inbox>>,
    #[cfg(target_os = "windows")]
    _ole: OleSession,
    #[cfg(target_os = "windows")]
    _drag_dispatcher: Rc<crate::file_drag::windows::WindowsDragDispatcher>,
    agent: Option<AgentBridge>,
    #[cfg(target_os = "windows")]
    _profile: BrowserProfile,
}
#[cfg(target_os = "windows")]
struct BrowserProfile(PathBuf);
#[cfg(target_os = "windows")]
impl BrowserProfile {
    fn new() -> std::io::Result<Self> {
        let root = std::env::var_os("MANIFOLD_WEBVIEW_DATA_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("manifold-editor-webview"));
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten().take(32) {
                let path = entry.path();
                if fs::read(path.join(".manifold-closed")).ok().as_deref() == Some(b"closed\n") {
                    let _ = fs::remove_dir_all(path);
                }
            }
        }
        let session = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)?
            .as_nanos();
        let path = root.join(format!("{}-{session}", std::process::id()));
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
}
#[cfg(target_os = "windows")]
impl Drop for BrowserProfile {
    fn drop(&mut self) {
        // A plug-in must not leave cleanup threads executing after its DLL
        // unloads. If the browser still holds files, retry on the next attach.
        if fs::remove_dir_all(&self.0).is_err() && self.0.exists() {
            let _ = fs::write(self.0.join(".manifold-closed"), b"closed\n");
        }
    }
}
thread_local! { static VIEWS: RefCell<HashMap<usize,Embedded>> = RefCell::new(HashMap::new()); static NEXT: RefCell<usize> = const { RefCell::new(0) }; }

fn emit_host_drag_ended(view_id: usize, result: crate::file_drag::DragEndResult) {
    let script = crate::file_drag::host_drag_ended_script(&result);
    VIEWS.with(|views| {
        if let Some(view) = views.borrow().get(&view_id) {
            let _ = view.webview.evaluate_script(&script);
        }
    });
}
/// Sendable token; actual WebView remains in UI-thread local storage.
pub struct NativeView {
    id: usize,
    owner: ThreadId,
    timer: Option<NativeTimer>,
}
impl NativeView {
    /// # Safety
    /// Parent is a live NSView/HWND on this thread, valid until stop/detach.
    pub unsafe fn new(
        parent: usize,
        root: PathBuf,
        width: u32,
        height: u32,
        creator: bool,
        on_tick: impl Fn() + 'static,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let root = root.canonicalize().ok();
        if root.is_none() && !crate::assets::has_embedded_assets() {
            return Err("missing editor assets directory".into());
        }
        #[cfg(all(target_os = "windows", target_env = "gnu"))]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
            static LOADER: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
            let loader = root
                .as_ref()
                .and_then(|dir| dir.parent())
                .into_iter()
                .flat_map(|parent| {
                    let mut paths = vec![parent.join("WebView2Loader.dll")];
                    if let Some(grandparent) = parent.parent() {
                        paths.push(grandparent.join("x86_64-win/WebView2Loader.dll"));
                    }
                    paths
                })
                .find(|path| path.is_file())
                .ok_or("Bundled WebView2 loader missing")?;
            let path: Vec<u16> = loader.as_os_str().encode_wide().chain(Some(0)).collect();
            // Keep the SDK loader mapped for this module's delayed import.
            // All browser calls and this load happen on the UI thread.
            if *LOADER.get_or_init(|| unsafe { LoadLibraryW(path.as_ptr()) } as usize) == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        let agent = creator.then(AgentBridge::start).transpose()?;
        let pending = agent.as_ref().map(|agent| {
            eprintln!("Manifold creator agent endpoint: {}", agent.address);
            agent.pending.clone()
        });
        let id = NEXT.with(|next| {
            let mut next = next.borrow_mut();
            *next += 1;
            *next
        });
        let receiver = Rc::new(RefCell::new(crate::inbox::Inbox::default()));
        let sender = Rc::clone(&receiver);
        #[cfg(target_os = "windows")]
        let ole = OleSession(unsafe {
            windows_sys::Win32::System::Ole::OleInitialize(std::ptr::null()) >= 0
        });
        #[cfg(target_os = "windows")]
        let drag_dispatcher = Rc::new(crate::file_drag::windows::WindowsDragDispatcher::new()?);
        #[cfg(target_os = "windows")]
        let drag_dispatcher_ipc = Rc::clone(&drag_dispatcher);
        #[cfg(target_os = "macos")]
        let url = "manifold://editor/index.html?editor=1";
        #[cfg(target_os = "windows")]
        let url = "http://manifold.localhost/index.html?editor=1";
        // Creator state lives in the native worker. A private browser profile
        // prevents editors from sharing a DAW's unrelated WebView2 cache.
        #[cfg(target_os = "windows")]
        let profile = BrowserProfile::new()?;
        #[cfg(target_os = "windows")]
        let mut context = wry::WebContext::new(Some(profile.0.clone()));
        #[cfg(not(target_os = "windows"))]
        let builder = WebViewBuilder::new();
        #[cfg(target_os = "windows")]
        let builder = WebViewBuilder::new_with_web_context(&mut context);
        #[cfg(target_os = "windows")]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            match std::env::var("MANIFOLD_WEBVIEW_BROWSER_ARGS") {
                Ok(arguments) => builder.with_additional_browser_args(&arguments),
                Err(_) => builder,
            }
        };
        let webview=builder.with_url(url)
          .with_background_color((14, 16, 21, 255))
          .with_initialization_script("window.addEventListener('error',e=>{const m={kind:'editor-error',source:'window.error',message:e.message||String(e.error||'error'),filename:e.filename||'',lineno:e.lineno||0,colno:e.colno||0,stack:e.error&&e.error.stack?String(e.error.stack):''};window.__manifoldLastEditorError=m;window.ipc.postMessage(JSON.stringify(m));});window.addEventListener('unhandledrejection',e=>{const r=e.reason;const m={kind:'editor-error',source:'unhandledrejection',message:r&&r.message?String(r.message):String(r),stack:r&&r.stack?String(r.stack):''};window.__manifoldLastEditorError=m;window.ipc.postMessage(JSON.stringify(m));});")
          .with_custom_protocol("manifold".into(),move |_,request| {
            let rel=request.uri().path().trim_start_matches('/');
            let file=root.as_ref().and_then(|dir| dir.join(rel).canonicalize().ok().filter(|file|file.starts_with(dir)&&file.is_file()));
            let (status,mime,body)=file
              .and_then(|file| fs::read(&file).ok().map(|body|(200,mime(&file),body)))
              .or_else(|| crate::assets::embedded_asset(rel).map(|(bytes,ct)|(200,ct,bytes.to_vec())))
              .unwrap_or((404,"text/plain",b"Asset not found".to_vec()));
            wry::http::Response::builder().status(status).header("Content-Type",mime).body(Cow::Owned(body)).unwrap()
          })
          .with_ipc_handler(move |request| {
            let body = request.body();
            let is_drag = crate::file_drag::looks_like_start_file_drag_body(body);
            let max_len = if is_drag {
              crate::file_drag::MAX_DRAG_IPC_BODY_BYTES
            } else {
              1024 * 1024
            };
            if body.len() > max_len {return;}
            if let Ok(message)=serde_json::from_str::<serde_json::Value>(body) {
              if crate::file_drag::is_start_file_drag_message(&message) {
                match crate::file_drag::parse_start_file_drag_message(&message) {
                  Ok(req) => match crate::file_drag::DragStageDir::default_dir()
                    .stage_bytes(&req.filename, &req.bytes)
                  {
                    Ok(staged) => {
                      #[cfg(target_os = "windows")]
                      drag_dispatcher_ipc.start_drag_deferred(staged, req.request_id, move |res| {
                        emit_host_drag_ended(id, res);
                      });
                      #[cfg(target_os = "macos")]
                      crate::file_drag::macos::start_drag_deferred(parent, staged, req.request_id, move |res| {
                        emit_host_drag_ended(id, res);
                      });
                    }
                    Err(err) => {
                      emit_host_drag_ended(
                        id,
                        crate::file_drag::DragEndResult::failure(None, req.request_id, err.to_string()),
                      );
                    }
                  },
                  Err(err) => {
                    emit_host_drag_ended(
                      id,
                      crate::file_drag::DragEndResult::failure(None, None, err.to_string()),
                    );
                  }
                }
                return;
              }
              if message["kind"]=="agent-result" {if let Some(pending) = &pending { AgentBridge::reply(pending,&message); }return;}
              if message["kind"]=="editor-error" {
                let loc = message["filename"].as_str().filter(|s| !s.is_empty()).map(|f| format!(" ({f}:{}:{})", message["lineno"].as_u64().unwrap_or(0), message["colno"].as_u64().unwrap_or(0))).unwrap_or_default();
                eprintln!("Manifold editor script{loc}: {}", message["message"]);
                return;
              }
              let chunk = matches!(message["kind"].as_str(), Some("resource-chunk" | "resource-meta-chunk" | "import-chunk"));
              sender.borrow_mut().push(body, chunk);
            }
          })
          .with_bounds(wry::Rect{position:wry::dpi::LogicalPosition::new(0,0).into(),size:wry::dpi::LogicalSize::new(width,height).into()})
          .build_as_child(&Parent(parent))?;
        VIEWS.with(|views| {
            views.borrow_mut().insert(
                id,
                Embedded {
                    webview,
                    receiver,
                    #[cfg(target_os = "windows")]
                    _ole: ole,
                    #[cfg(target_os = "windows")]
                    _drag_dispatcher: drag_dispatcher,
                    agent,
                    #[cfg(target_os = "windows")]
                    _profile: profile,
                },
            );
        });
        let timer = match NativeTimer::new(on_tick) {
            Ok(timer) => timer,
            Err(error) => {
                let view = VIEWS.with(|views| views.borrow_mut().remove(&id));
                drop(view);
                return Err(error.into());
            }
        };
        Ok(Self {
            id,
            owner: thread::current().id(),
            timer: Some(timer),
        })
    }
    pub fn poll(&self) -> Vec<String> {
        if self.owner != thread::current().id() {
            return Vec::new();
        }
        VIEWS.with(|views| {
            let views = views.borrow();
            let Some(view) = views.get(&self.id) else {
                return Vec::new();
            };
            if let Some(agent) = &view.agent {
                for (id, command) in agent.incoming.try_iter().take(16) {
                    let _ = view.webview.evaluate_script(&format!(
                        "window.manifoldNativeAgentRequest?.({id},{command});"
                    ));
                }
            }
            view.receiver.borrow_mut().poll()
        })
    }
    pub fn focus(&self) -> bool {
        if self.owner != thread::current().id() {
            return false;
        }
        VIEWS.with(|views| {
            let views = views.borrow();
            let Some(view) = views.get(&self.id) else {
                return false;
            };
            view.webview.focus().is_ok()
        })
    }
    pub fn send(&self, text: &str) -> bool {
        if self.owner != thread::current().id() {
            return false;
        }
        let Ok(mut message) = serde_json::from_str::<serde_json::Value>(text) else {
            return false;
        };
        VIEWS.with(|views|{
            let views=views.borrow();let Some(view)=views.get(&self.id) else{return false;};
            match message["kind"].as_str() {
                Some("state")=>{if let Some(agent) = &view.agent {message["document"]["agentAddress"]=agent.address.clone().into();}let document=&message["document"];view.webview.evaluate_script(&format!("window.manifoldEditorReceive?window.manifoldEditorReceive({document}):(window.__manifoldPendingState={document});")).is_ok()},
                Some("creator-result")=>view.webview.evaluate_script(&format!("window.manifoldCreatorResult?.({message});")).is_ok(),
                Some("resource-result")=>view.webview.evaluate_script(&format!("window.manifoldResourceResult?.({message});")).is_ok(),
                Some("network-status")=>{let status=&message["network"];view.webview.evaluate_script(&format!("window.manifoldNetworkStatus?.({status});")).is_ok()},
                Some("quality-status")=>{let quality=&message["quality"];view.webview.evaluate_script(&format!("window.manifoldQualityStatus?.({quality});")).is_ok()},
                Some("parameters-delta")=>{let changes=&message["changes"];view.webview.evaluate_script(&format!("window.manifoldParameterDeltas?.({changes});")).is_ok()},
                Some("show")=>view.webview.set_visible(true).is_ok(),
                Some("hide")=>view.webview.set_visible(false).is_ok(),
                Some("resize")=>{
                    let width = message["width"].as_u64().unwrap_or(0).clamp(1, 4096) as u32;
                    let height = message["height"].as_u64().unwrap_or(0).clamp(1, 4096) as u32;
                    view.webview.set_bounds(wry::Rect {
                        position: wry::dpi::LogicalPosition::new(0, 0).into(),
                        size: wry::dpi::LogicalSize::new(width, height).into(),
                    }).is_ok()
                }
                _=>true,
            }
        })
    }
    pub fn stop(self) {
        drop(self);
    }
}
impl Drop for NativeView {
    fn drop(&mut self) {
        if self.owner != thread::current().id() {
            return;
        }
        self.timer.take();
        let view = VIEWS.with(|views| views.borrow_mut().remove(&self.id));
        if let Some(view) = view {
            let _ = view
                .webview
                .evaluate_script("window.dispatchEvent(new Event('pagehide')); ");
            // Destroying native windows can pump host messages. Release the
            // thread-local borrow before asking the OS to destroy the view.
            drop(view);
        }
    }
}
fn mime(file: &Path) -> &'static str {
    match file.extension().and_then(|s| s.to_str()) {
        Some("html") => "text/html",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    }
}
