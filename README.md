# ViceWide

Standalone GTA VI ultrawide, HUD, and camera mod for **Larp More Better (LMB 0.8.1 & 0.9.1)**, **Tequila Native (0.8.1, 0.8.2 & 1.0.0)**, and **CNF 2.0**, with automatic byte-signature detection and an in-game D3D12 menu.

> [!WARNING]
> **Pick the right DLL for your runner — do not mix them:**
> - **CNF 2.0** uses **`CNF_2.0/xinput1_4.dll`** in your **`bin` folder** (next to `cnf.exe`). Remove or disable any existing `dxgi.dll` in `bin` first — leaving `dxgi.dll` next to `winmm.dll` (MFG-Unlocker) drops performance to ~1 FPS.
> - **LMB 0.9.1** uses **`LMB_and_Tequila/dxgi.dll`** in your **LMB root folder** (where the launcher executable lives). It will not load from `bin` on 0.9.1.
> - **LMB 0.8.1** uses **`LMB_and_Tequila/dxgi.dll`** in your **`bin` folder**.
> - **Tequila Native** uses **`LMB_and_Tequila/dxgi.dll`** in your **`mods` folder**.

### Highlights
- **True ultrawide resolution & aspect ratio:** automatic physical display detection via `EnumDisplaySettingsW` (`auto_res = true`, works correctly with 125% / 150% Windows DPI scaling) or custom `res_x` / `res_y` — no stretching or black bars
- **LMB 0.8.1 & 0.9.1 support:** overrides LMB 0.9.1's Series S UI override so the pause map, cursor ring, icons, and labels align `1:1` on ultrawide
- **Tequila Native support (0.8.1, 0.8.2 & 1.0.0):** detects `tequila_native.dll`, hooks `CreateDXGIFactory1/2`, patches `settings::interface` into Series X mode, disables double-patching via `LARP_ULTRAWIDE=0`, and handles FOV chain calls
- **CNF 2.0 support (`xinput1_4.dll`):** loads as an `xinput1_4.dll` proxy (System32 ordinals `@2..@10`) so **XeSS MFG** via `winmm.dll` (MFG-Unlocker) runs at full speed; applies direct DXIL UI shader swaps (`wide_329.bin` & `mapwide.bin`, no ReShade) for `32:9` HUD at `4K` proportions, weapon wheel, shop/fridge world anchors, full-width pause map, and aligned crosshair; hooks `IDXGIFactory2::CreateSwapChainForHwnd` directly for the `F12` menu and toast
- **In-game Vice City D3D12 menu** (default **`F12`**, live-rebindable hotkey) with grouped **FOV**, **CAMERA**, and **HUD** sections
- **Live sliders:** Third-Person FOV, First-Person FOV, Vehicle FOV, Cutscene FOV, Vehicle Cam Height, and Safe Zone Min X/Y (applies live on HUD/menu reopen, edge-to-edge at max)
- **HUD scaling:** adjustable `hud_scale` (restart required) with properly scaled pause-map blips and city labels below `0.9`
- **World-space prompt & picker fix:** keeps closed interaction prompts and open item pickers anchored in world space when using narrow safe zones
- **Smooth camera interpolation** for FOV and vehicle camera height when entering/exiting vehicles
- **Launch toast** pinned top-left with live monitor resolution detection and smoothed Vice neon edge glow
- **Dynamic SDR/HDR swapchain detection** (`format` and `buffer_count` read directly from the swapchain)

### Install
1. Download and extract **`ViceWide-v0.6.0.zip`** from [Releases](https://github.com/HukeGIT/ViceWide/releases).
2. Copy **only the one DLL** for your runner (do not copy the README or the other folder):
   - **CNF 2.0:** copy `CNF_2.0/xinput1_4.dll` into the **`bin` folder** (next to `cnf.exe`). Remove any old `dxgi.dll` from `bin` first.
   - **LMB 0.8.1:** copy `LMB_and_Tequila/dxgi.dll` into the **`bin` folder**.
   - **LMB 0.9.1:** copy `LMB_and_Tequila/dxgi.dll` into the **root folder** (next to the launcher exe).
   - **Tequila 0.8.1 / 0.8.2 / 1.0.0:** copy `LMB_and_Tequila/dxgi.dll` into the **`mods` folder**.
3. Launch the game. You should see the ViceWide toast in the top-left corner; press **`F12`** in-game to open the menu (`vicewide.ini` and `vicewide.log` are generated automatically next to the DLL).

### Repository Layout
- **Repo root:** LMB & Tequila source (`dxgi.dll`)
- **`cnf-2.0/`:** CNF 2.0 source (`xinput1_4.dll`)

### Experimental Vodka Support
1. Keep Ultrawide ON in VODKA (leave `fov_scale` blank in `ultrawide\uw-options.ini`) so VODKA handles resolution and HUD.
2. Add `dxgi.dll` to the main VODKA folder (next to `vodka.exe`) and launch the game once to generate `vicewide.ini`.
3. In `vicewide.ini`, set `auto_res = false` and fill at least one FOV or camera height value (e.g. `thirdperson_fov_scale = 1.05`), then launch.

You get the `F12` menu, all live FOV sliders, and Vehicle Cam Height. HUD Scale and Safe Zone sliders are LMB-only — set `hud_scale` in VODKA's `uw-options.ini` instead.

### Screenshots

**In-Game Menu (`F12`)**

<img width="395" height="633" alt="Screenshot_781" src="https://github.com/user-attachments/assets/e49bfbe4-b32e-44f0-8aa7-fae7a08a7a72" />


**Third-Person FOV (Setting 1 vs. Setting 2)**

<img width="2560" height="720" alt="Screenshot_564" src="https://github.com/user-attachments/assets/04133313-20df-4d75-8bee-3302334d778d" />

<img width="2560" height="720" alt="Screenshot_566" src="https://github.com/user-attachments/assets/5ca955e9-8fe8-4151-a16f-ab61c9597128" />

**Vehicle FOV (Setting 1 vs. Setting 2)**

<img width="2560" height="720" alt="Screenshot_567" src="https://github.com/user-attachments/assets/db3b4233-582e-4622-92da-54826bc594f1" />

<img width="2560" height="720" alt="Screenshot_568" src="https://github.com/user-attachments/assets/f017f107-6d36-4f04-a8fe-0424fbfe37df" />

**Vehicle Camera Height (Raised)**

<img width="2560" height="720" alt="Screenshot_569" src="https://github.com/user-attachments/assets/c396974e-4271-4723-b2bd-489d85cc0427" />

---

*Verified live on LMB 0.8.1, LMB 0.9.1, Tequila 0.8.2, Tequila 1.0.0, and CNF 2.0 (`5120x1440`, 125% Windows scaling, XeSS MFG via `winmm.dll`). MIT Licensed. Based in part on [outcome/VI-Ultrawide](https://github.com/outcome/VI-Ultrawide) (`Copyright (c) 2026 PicaroDL`). See `LICENSE` and `THIRD_PARTY_NOTICES.md`.*
