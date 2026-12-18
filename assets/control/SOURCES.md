# Control Center assets

These meshes retain their original licenses, separately from Overseer's MIT source code.

| File | Original work / creator | License |
|---|---|---|
| `airpods.mesh` | [AirPods Pro](https://sketchfab.com/3d-models/airpods-pro-4478dddbfa244f6f9b93eebbd027a73b) by JY_JY_ | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| `sony-xm5.mesh` | [Sony Wh-1000xm5](https://sketchfab.com/3d-models/sony-wh-1000xm5-5d8aea0a780b49fa89c9c205912414e3) by [Zalaneke](https://sketchfab.com/Zalanekee) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| `mx-master-3s.mesh` | [Mouse Logitech MX Master 3S white](https://sketchfab.com/3d-models/mouse-logitech-mx-master-3s-white-dc82de97cbe64c6a8deae3328208c984) by [Guibazilla](https://sketchfab.com/Guibazilla) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| `iphone-13-pro-max.mesh` | [iPhone 13 Pro Max](https://sketchfab.com/3d-models/apple-iphone-13-pro-max-4328dea00e47497dbeac73c556121bc9) by DatSketch | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| `ipad-mini-6.mesh` | [iPad mini 6](https://sketchfab.com/3d-models/ipad-mini-6-2021-f363c2b1c74a462588db184bd4fb024e) by DatSketch | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |

All five meshes use normalized, simplified geometry, monochrome materials and terminal lighting. The AirPods case, lid and earbuds move independently with a custom hinge and lift animation. Mobile meshes use adjusted normals and opaque glass.

[SceneView's credited mirror](https://github.com/sceneview/sceneview/blob/main/assets/CREDITS.md) supplied the [AirPods](https://sceneview.dev/models/platforms/airpods_pro.glb), [iPhone](https://sceneview.dev/models/platforms/iphone_13_pro_max.glb) and [iPad mini](https://sceneview.dev/models/platforms/ipad_mini_6.glb) GLBs. Sony and MX Master downloads came from Sketchfab. Use `scripts/import_control_model.py` with the `mobile` argument for the iPhone and iPad mini.

Bluetooth names select representative models and may omit the generation. Other built-in avatars, including iPad Pro, Galaxy Buds FE, AULA F99 Pro and the generic mouse, use original approximate geometry.

The [Keychron K8 Pro CAD](https://github.com/Keychron/Keychron-Keyboards-Hardware-Design/tree/main/K-Pro-Series/K8%20Pro) permits personal derivatives but [restricts redistribution](https://github.com/Keychron/Keychron-Keyboards-Hardware-Design/blob/main/LICENSE). A personal mesh may be installed at `$XDG_CONFIG_HOME/overseer/models/keychron-k8.mesh` (default `~/.config/overseer/models/`). It is not included in this repository.

# Implementation references

- [Raycast Speedtest](https://github.com/raycast/extensions/blob/main/extensions/speedtest/src/lib/speedtest.ts) wraps Ookla's CLI. [speedtest-rs](https://docs.rs/crate/speedtest-rs/latest) and [netrunner-core](https://docs.rs/netrunner-core/latest/netrunner_core/) were reviewed. Overseer instead supervises macOS `networkQuality -c -M 12 -I <wifi>` from Rust, avoiding another installed binary and automatic acceptance of Ookla terms. Like [Raycast Network Speed](https://www.raycast.com/koinzhang/network-speed), this uses Apple's measurement service. It tests the current Wi-Fi interface; `s` starts/cancels, and leaving Control Center cancels it.
- ICMP probes go to `1.1.1.1` over Wi-Fi, once per second while the Wi-Fi tab or live Teardown radio modules are visible. The last 120 attempts determine loss. Jitter is mean absolute change between adjacent successful RTTs; gaps are not interpolated. Loaded probes are colored separately. This is end-to-end latency/loss, not radio-level retransmission statistics.
- Wi-Fi and Bluetooth have no mutating API, scanning, pairing, connection, or power controls. Bluetooth uses the macOS known-device cache. For connected devices, `pmset -g accps -xml` fills missing battery readings on a unique name, vendor and product match. Missing levels stay unknown and disconnected readings are labeled cached. Location privacy can redact SSID/BSSID/country.
- [media-control](https://github.com/ungive/media-control) supplies live metadata, artwork and transport for the system's selected player. The picker also includes CoreAudio output sources and the last reported tracks of up to six players seen while their apps are still open. Transport applies to the system player, with an identity check before each command.
- [artem](https://github.com/FineFindus/artem) was reviewed for colored ASCII conversion. The TUI uses `image` plus per-cell RGB/luminance mapping so Ratatui owns clipping and colors. Artwork is decoded under size/allocation limits, never saved by the app. The waveform and stereo phase plot reuse the existing optional system-output capture; `e` toggles capture.
- Display arrangement uses CoreGraphics coordinates; brightness is read when the display exposes it. Audio routes/volume/mute use CoreAudio. Missing capabilities remain unavailable.
- Sound estimates output delay from the Core Audio I/O buffer, device latency, safety offset, and slowest output stream. Actual speaker or headphone delay can include buffering the driver doesn't report.
