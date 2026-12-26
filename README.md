# ViceWide

Standalone GTA VI ultrawide & camera mod for Larp MB (LMB), with byte-signature detection and an in-game D3D12 menu.

## Install
Drop `dxgi.dll` into `Larp MB\bin\dxgi.dll` (back up the original first). On first launch it creates `vicewide.ini` and `vicewide.log`.

## Features (`v0.3.0`)
- Ultrawide resolution and aspect ratio patches (`auto_res`, `res_x`, `res_y`)
- Loading screens forced to `fit` (full artwork with clean side bars on non-16:9 displays)
- In-game Vice City D3D12 overlay menu (default **`F12`**, live-rebindable hotkey) with grouped **FOV**, **CAMERA**, and **HUD** sections
- Live sliders: Third-Person FOV, First-Person FOV, Vehicle FOV, Cutscene FOV, Vehicle Cam Height, Safe Zone Min X/Y
- Smooth FOV and camera height interpolation when entering/exiting vehicles
- Gameplay camera freeze while the menu is open (keyboard stays active)
- HUD scale (`hud_scale`, restart required)
- Launch toast with live monitor resolution detection and subtle Vice neon edge glow
- Dynamic SDR/HDR swapchain format detection
- Upscaler disable option (`disable_upscaling`: `off`, `game`, `full`)

## Known Issues
- Setting `hud_scale` below `0.9` on super-ultrawide (`32:9`) can make pause-menu map icons appear large relative to the map frame. Workaround: use `hud_scale = 0.9` or `1.0`.

## Credits & License
Licensed under MIT. Based in part on [outcome/VI-Ultrawide](https://github.com/outcome/VI-Ultrawide) (`Copyright (c) 2026 PicaroDL`). See `LICENSE` and `THIRD_PARTY_NOTICES.md`.
