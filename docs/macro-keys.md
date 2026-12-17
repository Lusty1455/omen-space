# P1–P6 Hardware Macro Keys (Experimental)

<p align="center">
  <img src="../images/macro-keys.png" width="90%" alt="OMEN Space — P1–P6 Hardware Macro Keys Editor" />
</p>

OMEN Space supports hardware-backed **P1–P6** macro key initialization, live recording, and 5-layer programming on HP OMEN laptops whose Embedded Controller (EC) exposes the `0x20008` WMI macro table (`CommandType 0x0F` / `0x17`).

> **Experimental Status**: Unverified boards are intentionally left untouched by default so laptops without P1–P6 hardware or with different firmware layouts remain completely safe. Verified boards work automatically; candidate boards can opt in safely with a single module parameter.

---

## Supported & Priority Candidate Models

### 1. Verified (Enabled Automatically)

| Series | Representative Models | Verified Board IDs | Notes |
| --- | --- | --- | --- |
| **OMEN 17-ck0xxx** (2021, 11th Gen Intel / Cybug) | `17-ck0xxx`, `17t-ck000` | `88F7` | Full 5-layer hardware macro table (`OFDA`), suspend/resume restore, and default `F13`–`F18` mapping verified. |
| **OMEN 17-cm2xxx** (2023, 13th Gen Intel) | `17-cm2xxx` | `8BB0` | Verified in Issue #537 (BIOS `F.16`); physical P1–P6 keys and the same `OFDA` macro table verified. |

### 2. Priority Candidates (High Probability — Test with Opt-In Flag)

These models ship with physical left-column P1–P6 keys managed by OMEN Command Center / OMEN Gaming Hub on Windows and share the same WMI (`0x20008`) + EC + `atkbd` architecture. They are the top priority for community verification:

| Priority | Series | Representative Models | Example Board IDs | Notes |
| --- | --- | --- | --- | --- |
| **Tier 1 (Highest)** | **OMEN 17-ck0xxx** (other variants) | `17-ck0010nr`, `17t-ck000` | Other `17-ck0` boards | Same chassis and firmware generation as `88F7`. |
| **Tier 1 (Highest)** | **OMEN 17-ck1xxx** (2022, 12th Gen Intel) | `17-ck1021nr`, `17t-ck100` | `8A17`, `8A18` | Same `17-ck` chassis. Per-key RGB (`0461:4E9A`) uses USB HID for lighting, while P1–P6 macros still use EC/WMI. |
| **Tier 1 (Highest)** | **OMEN 17-cm2xxx** (other variants) | `17-cm2010nr`, `17t-cm200` | Other `17-cm2` boards | Same chassis and firmware generation as `8BB0` (verified in Issue #537). |
| **Tier 2 (High)** | **OMEN 17-ck2xxx** (2023, 13th Gen Intel) | `17-ck2039TX`, `17t-ck200` | `17-ck2` boards | Physical P1–P6 retained; please verify whether BIOS still accepts `0x20008 / 0x0F / 0x17`. |
| **Tier 2 (High)** | **OMEN 17-cb0xxx / 1xxx** (2019–2020) | `17-cb0020nr`, `17-cb1070nr`, `17t-cb100` | `8603` | Uses OMEN Command Center / Gaming Hub; default scancodes and `OFDA` layer order need confirmation. |
| **Tier 2 (High)** | **OMEN X 2S 15-dg0xxx** (2019, Dual-Screen) | `15-dg0010nr`, `15-dg0005TX` | `15-dg0` boards | Managed by OMEN Command Center / Gaming Hub; needs opt-in verification. |
| **Tier 2 (High)** | **OMEN 17-an0xxx / 1xxx** (2017–2018) | `17-an012dx`, `17-an120nr`, `17t-an000` | `17-an` boards | Earlier Command Center generation; check whether default scancodes and slot limits match. |
| **Tier 2 (High)** | **OMEN X 17-ap0xxx** (2017) | `17-ap010nr`, `17-ap020nr`, `17t-ap000` | `17-ap` boards | Early flagship chassis with left P1–P6 column; needs opt-in verification. |

### 3. Different Protocol / Community Adaptation Needed

These models either use a different underlying protocol or do not include a physical P1–P6 column, so they cannot directly reuse the current `0x20008` WMI macro table out of the box:

- **Original OMEN 15-5000 / 5100 / 5200 (2014–2015)**: Uses legacy standalone *HP OMEN Control* rather than the modern `0x20008` WMI macro table.
- **External OMEN USB Keyboards** (e.g., SteelSeries editions, OMEN Sequencer / Spacer): Handled by external USB HID firmware rather than the laptop EC/WMI path.
- **Models without a physical P1–P6 column**: `OMEN 17-db`, modern `OMEN 15/16`, and `Victus` laptops.

> **Have physical P1–P6 keys on one of these or another unlisted model?** You are very welcome to experiment with adapting it yourself (PRs are welcome), or open a report via **Submit Macro Report** with extra logs (`dmesg | grep -i hp_wmi`, `evtest` / `lsusb` output, or ACPI details) so we can try to investigate support together.

---

## Using Macro Keys (Supported Devices)

### 1. Five Simultaneously Active Trigger Layers

Unlike software profiles that require manual switching, all **5 layers (30 slots total)** are written into the laptop EC and stay active at the same time:

| Tab in GUI | Physical Trigger | Default Output |
| --- | --- | --- |
| **Direct** | Press `P1`–`P6` directly | `F13`–`F18` |
| **Ctrl + P** | Hold `Ctrl` + press `P1`–`P6` | Firmware default |
| **Shift + P** | Hold `Shift` + press `P1`–`P6` | Firmware default |
| **Alt + P** | Hold `Alt` + press `P1`–`P6` | Firmware default |
| **Extra** | Hardware extra layer (if emitted by EC) | Firmware default |

> When a custom macro is bound to `Ctrl/Shift/Alt + P`, the EC automatically releases the held modifier before replaying your recorded keystroke.

### 2. Recording Shortcuts & Sequences

1. Open **Macro Keys** in OMEN Space.
2. Select the trigger layer tab (`Direct`, `Ctrl + P`, `Shift + P`, `Alt + P`, or `Extra`) and click **Record** on any `P1`–`P6` row.
3. Choose a mode:
   - **Shortcut (Chord)**: Captures modifiers + one key (for example `Alt + Super + V` or `Super + F3`).
   - **Sequence**: Records every key press and release in order.
4. **Wayland Global Shortcut Tip**: If your compositor (Niri, GNOME, KDE, Hyprland) intercepts a system shortcut like `Super + Alt + V` during recording, toggle the **Ctrl / Shift / Alt / Super** buttons inside the recorder dialog first, then press just the main key (`V`).
5. **Special & Media Keys**: Use the **Quick special key** dropdown to insert `Pause`, `PrintScreen`, `Play/Pause`, `Mute`, `Volume Up/Down`, `Prev/Next`, or arrow keys cleanly without layout/IME interference.
6. Click **Save & Apply** to write the table to `/sys/devices/platform/hp-wmi/macro_table` and persist it to `/etc/omen-space/macros.json`.

### 3. Persistence, Suspend/Resume & Backup

- **Reboot & Suspend/Resume**: `omen-space-daemon` automatically restores `/etc/omen-space/macros.json` at boot, and `hp-wmi` replays the cached macro table after suspend/resume.
- **Backup & Restore**: Macro bindings are included in **Settings → Backup & Restore** (`Export` / `Import`). On unsupported machines, imported macro sections are safely skipped.
- **Reset**: Use **Clear** on a single key or **Reset All** to restore firmware defaults (`F13`–`F18`).

---

## Testing on a Priority Candidate Model (3 Steps)

If your laptop is in the **Priority Candidates** list above and shows the Hardware Detection screen in **Macro Keys**:

1. **Enable the opt-in probe temporarily** (does not persist across reboot unless you add a modprobe config):
   ```bash
   sudo modprobe -r hp_omen_extra hp_wmi && sudo modprobe hp_wmi force_macro_keys=1 && sudo modprobe hp_omen_extra
   ```
2. **Re-check & test**:
   - Click **Re-check** on the **Macro Keys** page (or press `P1`–`P6` while watching **Live Key Detection**).
   - If `/sys/devices/platform/hp-wmi/macro_table` appears, the editor will load automatically. Try recording a simple shortcut on `P1` and pressing it.
3. **Submit your hardware report** so your board ID can be added to the verified allowlist:
   - Click **Submit Macro Report** in the **Macro Keys** page (or **Settings → Debug Center → Macro Keys Hardware Diagnostics**).
   - Mention whether `P1`–`P6` work in Direct and `Ctrl`/`Shift`/`Alt` layers, and attach any relevant `dmesg | grep -i hp_wmi` output if something behaves differently.

---

## Reference Hardware Verification (`88F7`)

Verified end-to-end on **OMEN by HP Laptop 17-ck0xxx** (Board `88F7`, BIOS `F.50`, Arch Linux, Wayland/Niri):

- **Kernel driver (`hp-wmi`)**: Zero `AE_AML_BUFFER_LIMIT` errors on boot/reload; `/sys/devices/platform/hp-wmi/macro_table` (4096 bytes) exposed under board gating or `hp_wmi.force_macro_keys=1`; full table replayed after `systemctl suspend` resume.
- **Default mapping & D-Bus**: `evtest` verified paired `KEY_F13`–`KEY_F18` events with zero stuck keys; `dbus-monitor` verified `org.hp.omen.Platform.MacroKeyPressed("p1".."p6")` signals before and after suspend/resume.
- **Custom hardware macros**: Verified packed length-prefixed `OFDA` table encoding across all 5 simultaneously active trigger layers (`Direct`, `Ctrl + P`, `Shift + P`, `Alt + P`, `Extra`), Wayland global shortcut recording (`Alt + Super + V`, `Super + F3`, `Alt + Super + A`), `/etc/omen-space/macros.json` auto-restore, and `Settings → Backup & Restore` export/import.

---

## FAQ

- **Can I control per-key RGB on P1–P6?**
  - On 4-zone RGB keyboards (such as `88F7`, `gm2b=0x02`), P1–P6 physically share the left backlight zone and cannot be addressed individually.
  - On Per-Key RGB models (such as Primax `0461:4E9A`), individual LED slots exist in hardware and are tracked separately from this WMI macro feature.
- **How do I replay the in-app tutorial?**
  - Click the **Guide** button at the top-right of the **Macro Keys** page at any time.
