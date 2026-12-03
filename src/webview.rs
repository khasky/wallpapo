//! Thin helpers over the WebView2 COM API used by the wallpaper and settings windows.

use crate::{
    local_themes::{self, Body},
    util::data_dir,
};
use std::{cell::RefCell, path::Path, ptr, rc::Rc};
use webview2_com::{
    take_pwstr, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    NewWindowRequestedEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler,
};
use windows::{
    core::{Interface, Result, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{E_POINTER, HWND, RECT},
        System::Com::{STGM_READ, STGM_SHARE_DENY_NONE},
        UI::{
            Shell::{SHCreateMemStream, SHCreateStreamOnFileEx},
            WindowsAndMessaging::GetClientRect,
        },
    },
};

#[derive(Clone)]
pub struct Web {
    pub env: ICoreWebView2Environment,
    pub controller: ICoreWebView2Controller,
    pub core: ICoreWebView2,
}

type Done = Rc<RefCell<Option<Box<dyn FnOnce(Result<Web>)>>>>;

fn finish(done: &Done, result: Result<Web>) {
    if let Some(f) = done.borrow_mut().take() {
        f(result);
    }
}

/// Creates a WebView2 controller filling `parent`; `done` runs once on the UI thread.
pub fn create(parent: HWND, background: (u8, u8, u8), done: Box<dyn FnOnce(Result<Web>)>) {
    let done: Done = Rc::new(RefCell::new(Some(done)));
    let folder = HSTRING::from(data_dir().join("WebView2").as_os_str());
    let on_environment = done.clone();
    let environment_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |hr, environment: Option<ICoreWebView2Environment>| {
            let environment = match hr.and_then(|_| environment.ok_or(E_POINTER.into())) {
                Ok(e) => e,
                Err(e) => {
                    finish(&on_environment, Err(e));
                    return Ok(());
                }
            };
            let owned = environment.clone();
            let on_controller = on_environment.clone();
            let controller_handler = CreateCoreWebView2ControllerCompletedHandler::create(
                Box::new(move |hr, controller: Option<ICoreWebView2Controller>| {
                    let result = hr.and_then(|_| {
                        let controller = controller.ok_or(windows::core::Error::from(E_POINTER))?;
                        let core = unsafe { controller.CoreWebView2()? };
                        if let Ok(c2) = controller.cast::<ICoreWebView2Controller2>() {
                            let (r, g, b) = background;
                            unsafe {
                                c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                                    A: 255,
                                    R: r,
                                    G: g,
                                    B: b,
                                })?;
                            }
                        }
                        let web = Web {
                            env: owned,
                            controller,
                            core,
                        };
                        web.fit(parent);
                        unsafe { web.controller.SetIsVisible(true)? };
                        Ok(web)
                    });
                    finish(&on_controller, result);
                    Ok(())
                }),
            );
            if let Err(e) =
                unsafe { environment.CreateCoreWebView2Controller(parent, &controller_handler) }
            {
                finish(&on_environment, Err(e));
            }
            Ok(())
        },
    ));
    let result = unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &folder,
            None::<&ICoreWebView2EnvironmentOptions>,
            &environment_handler,
        )
    };
    if let Err(e) = result {
        finish(&done, Err(e));
    }
}

impl Web {
    pub fn fit(&self, parent: HWND) {
        let mut rect = RECT::default();
        unsafe {
            let _ = GetClientRect(parent, &mut rect);
            let _ = self.controller.SetBounds(rect);
        }
    }

    pub fn post(&self, json: &str) -> Result<()> {
        unsafe { self.core.PostWebMessageAsString(&HSTRING::from(json)) }
    }

    pub fn navigate(&self, url: &str) -> Result<()> {
        unsafe { self.core.Navigate(&HSTRING::from(url)) }
    }

    pub fn reload(&self) -> Result<()> {
        unsafe { self.core.Reload() }
    }

    pub fn focus(&self) {
        unsafe {
            let _ = self
                .controller
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }

    pub fn close(&self) {
        unsafe {
            let _ = self.controller.Close();
        }
    }

    pub fn browser_version(&self) -> String {
        let mut v = PWSTR(ptr::null_mut());
        unsafe {
            if self.env.BrowserVersionString(&mut v).is_ok() {
                return take_pwstr(v);
            }
        }
        String::new()
    }

    pub fn map_folder(&self, host: &str, folder: &Path) -> Result<()> {
        let core3: ICoreWebView2_3 = self.core.cast()?;
        unsafe {
            core3.SetVirtualHostNameToFolderMapping(
                &HSTRING::from(host),
                &HSTRING::from(folder.as_os_str()),
                COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
            )
        }
    }

    /// Shared hardening: no host objects or popups, app.local mapped to the theme
    /// folder, and every other request routed through the local theme sandbox.
    pub fn configure(&self, page_dir: &Path, dev_tools: bool) -> Result<()> {
        unsafe {
            let settings = self.core.Settings()?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            settings.SetIsStatusBarEnabled(false)?;
            settings.SetIsZoomControlEnabled(false)?;
            settings.SetAreDevToolsEnabled(dev_tools)?;
            let mut token = 0i64;
            self.core.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetHandled(true)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let filter = HSTRING::from("*");
            match self.core.cast::<ICoreWebView2_22>() {
                Ok(core22) => core22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    &filter,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )?,
                Err(_) => self.core.AddWebResourceRequestedFilter(
                    &filter,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                )?,
            }
            let env = self.env.clone();
            let dir = page_dir.to_path_buf();
            self.core.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let request = args.Request()?;
                    let mut uri = PWSTR(ptr::null_mut());
                    let mut method = PWSTR(ptr::null_mut());
                    request.Uri(&mut uri)?;
                    request.Method(&mut method)?;
                    let (uri, method) = (take_pwstr(uri), take_pwstr(method));
                    let Some(r) = local_themes::serve(&dir, &uri, &method) else {
                        return Ok(());
                    };
                    let stream = match r.body {
                        Some(Body::Bytes(b)) => SHCreateMemStream(Some(&b)),
                        Some(Body::File(f)) => SHCreateStreamOnFileEx(
                            &HSTRING::from(f.as_os_str()),
                            (STGM_READ | STGM_SHARE_DENY_NONE).0,
                            0,
                            false,
                            None,
                        )
                        .ok(),
                        None => None,
                    };
                    let response = env.CreateWebResourceResponse(
                        stream.as_ref(),
                        r.status,
                        &HSTRING::from(r.reason),
                        &HSTRING::from(r.headers.as_str()),
                    )?;
                    args.SetResponse(&response)
                })),
                &mut token,
            )?;
        }
        self.map_folder("app.local", page_dir)
    }

    /// Calls `f(source_url, message)` for string messages posted by pages.
    pub fn on_message(&self, f: impl Fn(String, Option<String>) + 'static) -> Result<()> {
        let mut token = 0i64;
        unsafe {
            self.core.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut source = PWSTR(ptr::null_mut());
                    args.Source(&mut source)?;
                    let source = take_pwstr(source);
                    let mut message = PWSTR(ptr::null_mut());
                    let message = args
                        .TryGetWebMessageAsString(&mut message)
                        .ok()
                        .map(|_| take_pwstr(message));
                    f(source, message);
                    Ok(())
                })),
                &mut token,
            )
        }
    }
}
