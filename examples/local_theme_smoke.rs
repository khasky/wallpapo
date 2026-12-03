//! Release check: imports a ZIP theme, reloads it, opens it in WebView2 through the
//! same sandbox as the wallpaper, and verifies icons, settings, blocked requests and
//! PNG export by reading back a pixel. Usage: local_theme_smoke <themes folder> <work folder>

// WebView2 only; on macOS and Linux the same checks run through the shared core tests.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    win::main();
}

#[cfg(windows)]
mod win {
    use std::{cell::Cell, fs, io::Write, path::PathBuf, rc::Rc};
    use wallpapo::{local_themes, system, util, webview};
    use windows::{
        core::w,
        Win32::{
            System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
            UI::WindowsAndMessaging::*,
        },
    };

    const SCENE: &str = r#"let blocked=0, count=0, speed=0;
    const ctx=document.querySelector('canvas').getContext('2d');
    function paint(){ctx.fillStyle=blocked===2 && count===1 && speed===7?'#20a050':'#c02020';ctx.fillRect(0,0,4,4);}
    addEventListener('wallpapo:icons',e=>{count=e.detail.length;paint()});
    addEventListener('wallpapo:settings',e=>{speed=e.detail.speed;paint()});
    for (const url of ['https://app.local/settings.html','https://offline.invalid/pixel']) fetch(url).catch(()=>{blocked++;paint()});"#;

    pub fn main() {
        let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        let (themes, work) = (args[0].clone(), args[1].clone());
        std::env::set_var("WALLPAPO_PROFILE_DIR", work.join("profile"));
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let fixture = work.join("fixture.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&fixture).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("index.html", options).unwrap();
        zip.write_all(b"<!doctype html><title>Import check</title><canvas width='4' height='4'></canvas><script src='scene.js'></script>").unwrap();
        zip.start_file("scene.js", options).unwrap();
        zip.write_all(SCENE.as_bytes()).unwrap();
        zip.finish().unwrap();
        let id = local_themes::import(Some(&fixture), None).expect("import");
        assert_eq!(
            local_themes::import(None, Some(&id)).expect("reload"),
            id,
            "reload changed theme ID"
        );

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("smoke"),
                WS_POPUP | WS_VISIBLE,
                -8000,
                -8000,
                480,
                360,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let result = Rc::new(Cell::new(1));
        let out = result.clone();
        webview::create(
            hwnd,
            (255, 255, 255),
            Box::new(move |web| {
                let web = web.expect("webview");
                web.configure(&themes, false).unwrap();
                let sender = web.clone();
                let requested = Cell::new(false);
                web.on_message(move |_, data| {
                    let data = data.unwrap_or_default();
                    if data == "ready" && !requested.replace(true) {
                        sender
                            .post(r#"{"t":"icons","vis":true,"r":[[2,3,14,19]]}"#)
                            .unwrap();
                        sender.post(r#"{"t":"settings","v":{"speed":7}}"#).unwrap();
                        unsafe { SetTimer(Some(hwnd), 1, 500, None) };
                    } else if let Some(rest) = data.strip_prefix("snapshot|") {
                        let png = rest.split('|').nth(1).unwrap_or("");
                        let dib = util::data_url_bytes(png).and_then(|b| system::png_to_dib(&b));
                        if let Some(dib) = dib {
                            let (w, h) = (
                                i32::from_le_bytes(dib[4..8].try_into().unwrap()) as usize,
                                i32::from_le_bytes(dib[8..12].try_into().unwrap()) as usize,
                            );
                            let at = 40 + ((h - 1 - 2) * w + 2) * 4;
                            let (b, g, r) = (dib[at], dib[at + 1], dib[at + 2]);
                            println!("export pixel=R{r} G{g} B{b}");
                            if (r, g, b) == (32, 160, 80) {
                                out.set(0);
                            }
                        }
                        unsafe { PostQuitMessage(0) };
                    }
                })
                .unwrap();
                web.navigate(&format!(
                    "https://app.local/local-theme.html?theme={id}&wallpaper=1"
                ))
                .unwrap();
                SNAPSHOT.with(|s| *s.borrow_mut() = Some(web));
            }),
        );
        unsafe { SetTimer(Some(hwnd), 2, 20_000, None) };
        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_TIMER && msg.hwnd == hwnd {
                    let _ = KillTimer(Some(hwnd), msg.wParam.0);
                    if msg.wParam.0 == 1 {
                        SNAPSHOT.with(|s| {
                            if let Some(web) = &*s.borrow() {
                                web.post(r#"{"t":"snapshot"}"#).unwrap();
                            }
                        });
                    } else {
                        println!("timeout");
                        break;
                    }
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::process::exit(result.get());
    }

    thread_local! {
        static SNAPSHOT: std::cell::RefCell<Option<webview::Web>> = const { std::cell::RefCell::new(None) };
    }
}
