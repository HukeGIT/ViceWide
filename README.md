# ViceWide

Standalone GTA VI ultrawide & camera mod for Larp More Better (LMB), with byte-signature detection and an in-game D3D12 menu.

### Highlights
- **Automatic ultrawide resolution & aspect ratio** (`auto_res = true` or custom `res_x` / `res_y`)
- **In-game Vice City D3D12 menu** (default **`F12`**, live-rebindable hotkey) with grouped **FOV**, **CAMERA**, and **HUD** sections
- **Live sliders:** Third-Person FOV, First-Person FOV, Vehicle FOV, Cutscene FOV, Vehicle Cam Height
- **HUD scaling & safe zones:** adjustable `hud_scale` (restart required) and per-axis Safe Zone Min X/Y floor overrides so you can center the HUD on `21:9` / `32:9` displays
- **Smooth camera interpolation** for FOV and vehicle camera height when entering/exiting vehicles
- **Launch toast** pinned top-left with live monitor resolution detection and subtle Vice neon edge glow
- **Dynamic SDR/HDR swapchain detection** (`format` and `buffer_count` read directly from the swapchain)

### Experimental Vodka Support
1. Keep Ultrawide ON in VODKA (leave fov_scale blank in ultrawide\uw-options.ini) so VODKA handles resolution and HUD.
2. Add the dxgi.dll to the main vodka folder (next to vodka.exe), launch the game once to generate the ViceWide config.
3. In vicewide.ini, set auto_res = false and fill at least one FOV/height value (e.g. thirdperson_fov_scale = 1.05), then launch.

You get the F12 menu, all live FOV sliders and Vehicle Cam Height. HUD Scale and Safe Zone sliders are LMB-only. Set hud_scale in VODKA's own uw-options.ini instead.

### Screenshots

**In-Game Menu (`F12`)**

<img width="394" height="634" alt="Screenshot_565" src="https://github.com/user-attachments/assets/539c35c9-92d7-4cd0-a290-ae88c933d6ce" />

**Third-Person FOV (Setting 1 vs. Setting 2)**

<img width="2560" height="720" alt="Screenshot_564" src="https://github.com/user-attachments/assets/04133313-20df-4d75-8bee-3302334d778d" />

<img width="2560" height="720" alt="Screenshot_566" src="https://github.com/user-attachments/assets/5ca955e9-8fe8-4151-a16f-ab61c9597128" />

**Vehicle FOV (Setting 1 vs. Setting 2)**

<img width="2560" height="720" alt="Screenshot_567" src="https://github.com/user-attachments/assets/db3b4233-582e-4622-92da-54826bc594f1" />

<img width="2560" height="720" alt="Screenshot_568" src="https://github.com/user-attachments/assets/f017f107-6d36-4f04-a8fe-0424fbfe37df" />

**Vehicle Camera Height (Raised)**

<img width="2560" height="720" alt="Screenshot_569" src="https://github.com/user-attachments/assets/c396974e-4271-4723-b2bd-489d85cc0427" />

### Install
1. Drop `dxgi.dll` from the zip into `Larp MB\bin\dxgi.dll`.
2. Launch the game. Press **`F12`** in-game to open the menu (`vicewide.ini` and `vicewide.log` are generated automatically).

### Known Issues
- Setting `hud_scale` below `0.9` on `32:9` displays can make pause-menu map icons appear large relative to the map frame. Workaround: use `hud_scale = 0.9` or `1.0`.

*MIT Licensed. Based in part on [outcome/VI-Ultrawide](https://github.com/outcome/VI-Ultrawide) (`Copyright (c) 2026 PicaroDL`). See `LICENSE` and `THIRD_PARTY_NOTICES.md`.*
