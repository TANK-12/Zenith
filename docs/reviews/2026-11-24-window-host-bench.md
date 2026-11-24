# Window host bench: wry against Tauri 2
date: 2026-11-24 · for: ADR-006 (the window host is picked from measured numbers)

Measured by an Opus helper for task 1394 on the laptop (12 threads, 31 GiB
RAM, Intel iGPU), in a scratch folder outside the repo
(~/.cache/zenith-host-bench: host sources, bench.py, results.jsonl,
quick.jsonl). Both hosts open a 1280x800 window titled Zenith on a page
from a local http server and print a line when it has loaded. They ran
headless under GTK's Broadway backend (no GL, software drawn), so the
start and memory numbers are relative, not what a real Wayland session
gives. Release builds, `-j 6`.

| | wry 0.57.3 + tao 0.37.3 | Tauri 2.12.7 (wry feature only) |
|---|---|---|
| Crates built (Linux) | 141 | 253 |
| Crates in Cargo.lock | 261 | 419 |
| Downloaded by the first build | 86 MB | 157 MB |
| Cold release build | 66.9 s | 145.5 s |
| Rebuild after touching main.rs | 1.9 s | 24.7 s |
| target folder | 577 MB | 1126 MB |
| Binary (stripped) | 1.74 MB (1.19 MB) | 10.17 MB (6.25 MB) |
| Start to page loaded, 7 runs, median (range) | 300 ms (237-452) | 234 ms (208-318) |
| Same, 15 quick runs | 254 ms (221-283) | 234 ms (194-282) |
| Memory (PSS, host and WebKit) 3 s after load | 171 MiB | 183 MiB |
| CPU at rest over 10 s | 0.0% | 0.0% |

## Verdict
wry. Half the crates, half the build time and disk, a binary a fifth the
size and rebuilds in 2 s instead of 25 s, which matters most for AI
sessions that rebuild often. Start time and memory are close (the ranges
overlap; both sit on the same WebKitGTK). Tauri's extras (capabilities,
plugins, bundler) serve pages packed inside the app; Zenith's pages come
from zenithd over http. Tauri is built on wry, so moving up later is cheap.

## Read, not measured
Both do custom protocols, several windows, WebView2 on Windows and WKWebView
on macOS. Neither is a compositor: Zenith as the whole desktop (Phase 6)
would run inside one such as cage. Under Broadway, WebKitGTK 2.54 needed
the screen resolution pinned to 96 as well as gtk-xft-dpi, or pages saw a
pixel ratio of -1/96.
