# Third-party dependencies

## Microsoft Edge WebView2

Wallpapo renders its pages with the Microsoft Edge WebView2 Runtime and ships `WebView2Loader.dll` from the WebView2 SDK, obtained at build time through the [`webview2-com`](https://crates.io/crates/webview2-com) crate.

- Documentation: https://learn.microsoft.com/microsoft-edge/webview2/
- WebView2 is subject to its own license terms, which are not changed by this project's GPL-3.0 license.

## System web engines on macOS and Linux

On macOS pages are shown by the system WKWebView; on Linux by WebKitGTK, which the packages depend on but do not ship.

## Rust crates

The host links the crates listed in `Cargo.lock`, among them `windows` and `webview2-com` on Windows, `tao`, `wry`, `tray-icon`, `objc2` and `gtk` on macOS and Linux, and `serde_json`, `zip` and `flate2` everywhere. Each keeps its own license (MIT and/or Apache-2.0).
