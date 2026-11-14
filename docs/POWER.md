# opencc600 — power and battery life

Battery life is a core requirement of a bike computer: a firmware that records perfectly but dies after 6 hours
is useless on a long ride. This document collects what consumes, what we know, how we measure, and the levers.
Context: [PRODUCT.md](PRODUCT.md), hardware: [REVERSE_NOTES.md](REVERSE_NOTES.md).

## Target

- **At least the vendor firmware's battery life** in the same use (GNSS recording, screen on, sensors).
  *(To find: the CC600 rated autonomy, and to measure: the vendor firmware on our unit, same scenario.)*
- Battery: **1800 mAh** Li-ion. Rough budget: 20 h needs ~90 mA average, 30 h ~60 mA, 40 h ~45 mA
  (ignoring the end-of-discharge margin).
- Off / standby: the nRF stays powered when the ESP32 is off; its drain sets how long the unit can sit on a shelf.
  *(To measure.)*

## Who consumes

Only order-of-magnitude figures from datasheets until we measure on this board: nothing below is a CC600
measurement unless marked so.

| Consumer | Controlled by | What we know | Levers |
|---|---|---|---|
| ESP32-S3 CPU (240 MHz, dual core) | us | runs at max clock, **never sleeps** today | async idle, lower clock, light sleep |
| 2 MB quad PSRAM | us | on, 80 MHz | keep it, but avoid needless traffic (framebuffer copies) |
| Backlight (GPIO45, LEDC 20 kHz) | us | from the ambient light sensor (`auto_backlight`, `ui::light`: 10 % dark to 100 % bright), else the `backlight` setting | curve, timeout, dimming |
| ST7789 panel | us | full frame redrawn when the view changes, ≤ 5 Hz | redraw only on change, 1 Hz data screens, panel sleep / idle mode |
| AG3352Q GNSS | us (power through the nRF, `$PAIR`) | 4 constellations, 1 Hz, ~2.6 KB/s of NMEA | constellations, sentences, power modes, off when not recording |
| nRF co-processor | its own firmware | sensor stream 5 Hz once started, ANT+ | little; its UART traffic wakes the ESP32 |
| BLE (ESP32) | us | sensors and the Musette link, always on | connection parameters, scan windows |
| Wi-Fi (ESP32) | us | not used yet | only for the sync at home, short sessions |
| Flash writes | us | ride appends, sector erases | batch writes (trade-off with crash loss) |
| Buzzer | us (through the nRF) | short sounds | negligible |

## What we already know

- The ESP32-S3 runs at **240 MHz**. Embassy already idles the CPU between events (`waiti`), but there is no
  light sleep and no clock scaling.
- The screen is redrawn whenever what it shows changes (up to 5 Hz), and the full 150 KB frame is sent each time
  (11 ms of bus + CPU copy per frame, see REVERSE_NOTES.md).
- The GNSS output is trimmed to what we use (GGA, RMC, GSV every 5 s); the Airoha `$PAIRSAT` reports (~1.2 KB/s)
  are still sent and thrown away.
- The nRF powers the GNSS: it can be left **off** after a power cycle (seen once) and comes back with a cold
  start. c606-oss parks the receiver in a low-power RTC mode with `$PAIR650,0` instead of cutting it, which
  keeps ephemerides for a fast hot start. The CC600 vendor app does not: it cuts the receiver through the nRF
  after 5 min of pause (see below).
- The vendor keeps A-GNSS data in `/CONFIG/<t>_agnss.bin` (157 KB): assisted start = less time with the GNSS at
  full power before a fix.
- The ambient light sensor works (`F1 04`, raw level ~1000 indoors at night): automatic backlight is possible.
- The board temperature reads ~30 °C in a 20–22 °C room with USB plugged in and the CPU never sleeping: the
  heat is wasted energy, and a first rough indicator.

## What the vendor firmware does

Read in the vendor app (ota_1, `506_SE_V1.407`) with Ghidra on 2026-11-03, plus its own logs
(`dump/vendor_files/LOG`). Addresses are in the ota_1 image as mapped; the Ghidra project is in
`dump/vendor_ghidra/` (git-ignored).

### CPU

- **240 MHz, always.** `esp_clk_init` (`FUN_42002a04`) asks `rtc_clk_cpu_freq_mhz_to_config` for 240 MHz.
- **No power management.** The image has no ESP-IDF power-management locks (`rtos0` / `rtos1`): the app is very
  likely built without `CONFIG_PM_ENABLE`, so it has no clock scaling and no automatic light sleep.
- **Several periodic wake-ups:**
  - the UI task polls its event queue every 20 ms (`FUN_4208de28`);
  - the LVGL tick is an esp_timer every **2 ms**;
  - the screen/battery task runs every 100 ms.

### Screen/battery task

`FUN_420b32c8` runs every 100 ms, only in the normal running state. It reads 16 bytes of settings at
offset 0x70 on every tick:

| Offset | Setting | Unit / note |
|---|---|---|
| 0x70 | *PauseTimeOfIdle* | screen-off delay without a ride, s |
| 0x72 | *AutoPowerOff* | s, at least 300 (`FUN_4200dcd0`) |
| 0x74 | "long power" flag | no setter found |
| 0x75 | *AutoTurnOffScreen* | on/off |
| 0x76 | *AutoPowerOff* | on/off |
| 0x77 | brightness | bits 0–6: level 0–100; bit 7: auto mode |
| 0x78 | *PauseTimeOfRide* | screen-off delay during a pause, s |

The phone app writes these settings (`FUN_420b59ac`, sync command 0x16, *AutoPowerOff* sent in minutes).

### Backlight

`FUN_420b2cec` drives levels 1–100 % through LEDC at `level × 0.7 × 1024 / 100`, so 100 % in the UI is
**70 % PWM duty**. The level is at least 5 % when the screen comes on (`FUN_420b2c70`).

*Auto(Light)* mode works like this:
- target level = ambient light × K, clamped to 1–100;
- K is learned when the user moves the slider in auto mode: K = chosen level / current light;
- the target is computed every third tick (300 ms, the nRF light rate) and only acted on when it differs from the
  current level by at least 3 points;
- the level then ramps 0.4 point per tick (4 %/s) until it is within 0.1 of the target.

### Screen off

`FUN_420b301c` turns the screen off:
- it sets the backlight to 0 and keeps the level for the wake-up (`FUN_420b30dc`);
- it posts event 0x80 to the UI task (0x7F on wake).

**The panel itself stays on:**
- the vendor's ST7789 driver (an esp_lcd panel, `0x42038xxx`) never sends `SLPIN` (0x10). Its init sends
  `SLPOUT`, ..., `INVON`, `DISPON` (`FUN_42038644`); it has a `DISPON`/`DISPOFF` entry (`FUN_42038904`), and
  nothing was found calling it with off;
- the LVGL flush callback (`FUN_420381ac`) draws whatever the screen state, through two 28.8 KB DMA buffers
  (240 × 60 px).

Whether a page stops refreshing on the 0x80 event is not known: the page handlers were not read.

While the screen is off:
- touch is not read (`FUN_42038598` checks the screen-off flag);
- a key press only wakes the screen. The nRF key handler (`FUN_42043f88`) logs "Screen up clear for Key" and
  does not pass the key to the UI.

What turns the screen off:
- **Long press on key 0 during a ride**: the screen goes off at once (`FUN_42043f88` → `FUN_420b301c`; the help
  text reads *Top Button A: Long Press to Screen-off*). Without a ride, the same press opens *Power Off ?*
  (UI event 0x2F).
- *AutoTurnOffScreen* with *PauseTimeOfIdle*: no ride recording.
- *AutoTurnOffScreen* with *PauseTimeOfRide*: ride paused (ride state `PAUSING`).
- The "long power" flag: the screen goes off after **15 s**, and during a manual pause a speed above
  **5 km/h** wakes it. Nothing found sets this flag, and no "longpower" line appears in the logs.

Never while riding, apart from the long press. The user's three days of vendor logs have no "Screen off for …"
line at all.

### Auto power off

- It counts only while no ride is recording (ride state `INIT`).
- When the timer expires, the firmware wakes the screen and raises the power-off event (9, *Auto Power Off*).

### Low battery

`FUN_420b3110` acts on battery only, and resets when the charger is plugged in:
- **≤ 19 %**: low-battery pop-up;
- **≤ 9 %**: the same pop-up again;
- **≤ 4 %**: power off (*Low Power Off*).

The factory log of 2023 shows the sequence.

### GNSS

The receiver is switched through the nRF, by callbacks registered at start (`FUN_420b41f8` → `FUN_420ecec4`):

| Function | nRF command | Action |
|---|---|---|
| `GpsOpen` (`FUN_420ed1ac` → `FUN_420b39e4`) | `E2 02 07 .. 01` | power on |
| `GpsClose` (`FUN_420ed214` → `FUN_420b39d0`) | `E2 02 07 .. 00` | power off |
| hard reset (`FUN_420b39f8`) | `E2 02 07 .. 02` | logged `GpsHdRst` |

When it switches the receiver (ride state machine `FUN_42041cb0`):
- **Off after more than 5 minutes of pause**: in `RIDE_STATE_PAUSING`, once a duration field of the ride data
  (id 0x0D, +0x1C) passes 299 s, most likely the time spent paused. The extra check is a stub that always passes
  (`FUN_421cfbf8` returns 0xFF).
- **On again at the end of a ride** (`RIDE_STATE_ENDING` / `ENDWITHOUTFIT`), and probably when the ride
  resumes (a third `GpsOpen` call at 0x42043ca3, not decompiled).
- Both are skipped when a flag (byte 8 at 0x3FC9886C) is set: probably indoor rides.
- **Otherwise on all the time**, with or without a ride. There is no auto power off during a ride, so the
  receiver runs for the whole time the device is on.

**No `$PAIR650` command in this firmware**: only its ack (`$PAIR001,650`) is parsed. The parking seen in
c606-oss is not what the CC600 vendor app does. At start it sends EPO / A-GNSS (`$PAIR470`/`490`/`491`) and the
time (`$PAIR590`).

### BLE

While a paired sensor is missing, it scans for 25 s about every 52 s (`StartBleScanManagement`, logs of
2026-10-15 with the H9 strap away).

### What this means for us

- The vendor saves energy in only three ways: the backlight (70 % cap, auto, timeouts), the GNSS cut after 5 min
  of pause, and auto power off. The CPU runs at 240 MHz without sleeping, the panel is never put to sleep, and
  LVGL ticks every 2 ms. Our light sleep, clock scaling and `SLPIN` work would go beyond it.
- Its 70 % PWM cap and its 5 % floor are worth copying, after we check that the panel is still readable. Our
  backlight goes up to 100 % duty (`main.rs`, `set_duty(backlight)`), so at full brightness it draws up to ~40 %
  more than the vendor's.
- Its auto brightness learns K from the slider, which is a good idea for our `ui::light` curve.
- Cutting the GNSS after a long pause is cheap to copy, but costs a restart on resume. With our A-GNSS work and a
  parked receiver (`$PAIR650`) instead of a power cut, the restart could be a hot start.
- A long press on key 0 during a ride to turn the screen off is a simple manual lever.

## How we measure

The case is not opened, so no current probe on the rails, and **plugged into USB the battery charges**: the unit
must run on battery during a measurement. Simple ways, cheapest first:

1. **Battery run, read back afterwards (reference method, no hardware)**: the firmware appends one line a minute
   to `/power/<run>.csv` on our littlefs: uptime, battery millivolts and percent from the nRF, the configuration
   under test (backlight, GNSS mode, CPU clock...). Charge to 100 %, unplug, let it run; plug back in and read the
   file over the serial link to plot it. The ride-store guarantee applies: the last acknowledged line survives
   the battery dying. Below 3 % the firmware writes an end-of-run line and powers off cleanly (`power_off`).
   - A **full discharge** gives the real battery life, nRF included, with no assumption.
   - A **partial run** (100 % → 70 %) is enough to compare two configurations, less precisely (the nRF percent
     is coarse and the voltage curve is not linear).
2. **USB power blocker (live logs on battery, ~5–10 €)**: an adapter that cuts the USB +5 V and keeps D+/D−
   ("USB power blocker", "data only", e.g. PortaPow), or a cable with its VBUS wire cut. The unit then runs on
   battery while `/dev/ttyACM0` still carries the logs: ideal for live A/B comparisons and for watching a
   discharge. *To check on the CC600: the ESP32-S3 USB-Serial-JTAG should enumerate without VBUS since the chip
   is powered by the battery; quick test: plug through the blocker and look for `/dev/ttyACM0`.*
3. **USB input current with a full battery** *(hypothesis to check)*: once the charger has finished, the USB input
   current may be close to the system draw; a USB power meter would then give a fast A/B comparison. To validate
   against method 1 before trusting it.
4. **Firmware counters**: time spent awake vs idle per executor, redraws per minute, bytes received per link.
   Cheap, always on in debug builds, and they explain *why* a configuration draws more.

Each lever below gets an A/B measurement before it becomes a default. Results go in the table at the end.

## Levers, by expected gain

1. **Backlight**: likely the largest consumer while the screen is lit. Automatic level from the ambient light
   sensor, done; its curve rises with the light, to turn down in daylight if the panel stays readable (*to check:
   is the CC600 panel transflective?*), timeout
   with wake on key press, lower default level, short boost on alerts.
2. **CPU sleep and clock**: let the CPU sleep between events (light sleep with the UART / timer wake-ups that
   the links need), run at 80 or 160 MHz when 240 MHz is not needed (the display flush and FIT writes are short).
   The GNSS DMA keeps receiving while the CPU sleeps; the nRF UART needs its FIFO drained in time
   (~11 ms at 115200 baud).
3. **GNSS configuration** (Airoha `$PAIR` commands, values to check on this receiver):
   - only the sentences we use: **done** (`$PAIR062`: GGA + RMC every fix, GSV every 5 s, ~19 → ~7 sentences/s).
     `$PAIRSAT` and the other Airoha outputs are not controlled by `$PAIR062` (still ~1.2 KB/s, command to find);
   - constellations (`$PAIR066`): e.g. GPS + Galileo vs all four; fewer constellations should save power but
     lengthen the time to fix and degrade it under trees and in valleys. User-selectable, default from measurements;
   - the receiver's own power-saving modes, if any are usable at 1 Hz on a bike;
   - parked in RTC / backup mode (`$PAIR650`) instead of off between rides, plus A-GNSS / EPO, for hot starts.
4. **Display work**: redraw only what changed and at most once per second on data screens (partial windows,
   CASET/RASET already supported), panel sleep (`SLPIN`) when the screen is off.
5. **Radios**: Wi-Fi only for the sync at home, BLE with relaxed connection intervals, ANT+ left on the nRF.
6. **Storage**: keep appends batched (e.g. every 10–30 s); each append costs a flash program and sometimes an
   erase. Balance with the power-cut guarantee (what is buffered in RAM is lost on a crash).
7. **Standby**: auto power-off after inactivity when not recording, through the nRF (`power_off`), never during
   a ride.

## Open questions

- Vendor battery life on this unit, same scenario (reference to beat).
- nRF and GNSS current in each state; whether the nRF can lower its sensor stream rate.
- Is method 2 (USB current at full charge) reliable on this charger?
- Is the panel readable in sunlight with the backlight off? (PRODUCT.md, open questions)
- Ambient light sensor range: tag 600 seems to saturate near 2600 under a phone torch; what does it read in
  direct sunlight? (PRODUCT.md, open questions)
- Is the nRF power-on command every 5 s needed? (PRODUCT.md, open questions)
- Which ESP32-S3 sleep mode is compatible with keeping both UART links and the BLE link alive.
- Vendor app, still open:
  - does a page stop refreshing when the screen is off (event 0x80 in the page handlers)?
  - what sets the "long power" flag (settings byte 0x74)?
  - is the ride data field that triggers the GNSS cut (id 0x0D, +0x1C) really the time spent paused?
  - does a resume turn the GNSS back on (the `GpsOpen` call at 0x42043ca3)?

  Cheapest check for the last two: a ride on the vendor firmware with a pause of more than 5 min, then read its
  log for `GpsClose!` / `GpsOpen!`.

## Measurements

| Date | Firmware / config | Method | Result |
|---|---|---|---|
| — | — | — | *none yet* |
