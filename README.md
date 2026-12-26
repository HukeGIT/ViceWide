# ViceWide

Standalone GTA VI ultrawide mod built for Larp MB (LMB), with byte-signature detection and live INI hot-reload.

Drop `dxgi.dll` next to `victory.exe` (in LMB: `bin\dxgi.dll`). On first launch it creates `vicewide.ini` and `vicewide.log`.

## Features (`v0.1.0`)
- Ultrawide resolution and aspect ratio patches
- Gameplay and cutscene FOV scaling (`thirdperson_fov_scale`, `firstperson_fov_scale`, `cutscene_fov_scale`) with live 500 ms `vicewide.ini` hot-reload
- HUD scale (`hud_scale`, restart to apply) and safezone minimum overrides (`safezone_min_x`, `safezone_min_y`)
- Upscaler disable options (`disable_upscaling`)
- Clean launch-truncated `vicewide.log` with explicit signature match/mismatch logging

## Roadmap
- `v0.2.0`: Floating draggable `F10` ImGui overlay (saving position to `vicewide.ini`), live sliders, cutscene pillarbox bars, Copy Diagnostics
- `v0.3.0+`: Separate vehicle FOV and camera height patches

## Credits & License
Based in part on MIT-licensed code from [outcome/VI-Ultrawide](https://github.com/outcome/VI-Ultrawide) (`Copyright (c) 2026 PicaroDL`). See `LICENSE` and `THIRD_PARTY_NOTICES.md`.