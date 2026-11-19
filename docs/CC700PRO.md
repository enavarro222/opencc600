# GEOID CC700 Pro: hardware survey and porting notes

Survey of one CC700 Pro unit on 2026-11-18, over the USB-C port only (case closed), vendor firmware running. Every
step was read-only: no flash write, no eFuse write. Same method as [CC700.md](CC700.md). Paths starting with
`dump/cc700pro/` are local files, **not** in this repository.

The open firmware [c606-oss](https://github.com/HighwayStar/c606-oss) already runs on this model (`BOARD=cc700pro`,
verified on one unit on 2026-09-23 with the same vendor build `CC700Pro_V1.712`); its `docs/HARDWARE.md` sections
*Magene C706*, *Magene C606 Pro* and *Geoid CC700 Pro* are the reference for what is not re-measured here.

## Summary

**The CC700 Pro is not the CC600 board.** It is a Magene C606 Pro: same ESP32-S3 + nRF + Airoha GNSS, but an 8-bit
panel bus on other pins, 8 MB octal PSRAM, a 4 GB eMMC instead of a flash `storage` partition, a touch panel, and a
partition table with two 8 MB OTA slots. Since 2026-11-18 our single image runs on it: the board is told at boot
from the eFuses (`firmware/src/board.rs`), our littlefs is a file on the eMMC, `tools/flash.py` knows its layout,
and a tap on a key's label clicks that key (2026-11-19). Not ridden yet.

| | CC600 / CC700 | CC700 Pro | Impact on our firmware |
|---|---|---|---|
| SPU ID (NVS `Res1Page11`) | 345 / 389 | **390** (FCC 2A2L5-390), model `CC700P`, SpuVersion 0x110d | `identity`: SPU ID 390 → `Model::Cc700Pro` (the `CC700` name prefix would match it too) |
| PSRAM | 2 MB quad | **8 MB octal** (eFuse `PSRAM_CAP` 8M, AP_3v3) | `PsramMode::OctalSpi`; PSRAM pins 33..37 taken, so no 16-bit bus |
| Flash | 16 MB (Puya / GigaDevice) | 16 MB GigaDevice `c8/4018`, DIO 80 MHz (header `4f`) | none |
| Partitions | ota 2 × 4224K + `storage` 7800K | `ota_0` 0x020000 / `ota_1` 0x7F0000, **0x7D0000 (8000K) each, no `storage`** | storage elsewhere; flash tool layout table |
| Data storage | littlefs in flash | **eMMC on SDMMC** (c606-oss: `MT3204`, 3.6 GB, one FAT volume, no partition table), mounted `/sdcard` | new block device |
| Panel | ST7789 240x320, i80 **16-bit** D0..D15 = 4,38,5,37,6,36,7,35,8,34,9,33,10,47,11,48 | ST7789 240x320, i80 **8-bit** D0..D7 = **4,38,5,48,6,47,7,11**; DC 40, WR 3, CS 2, RD 39 high | bus width + pins; pixels go out in two bytes (swap) |
| Panel init | C606 table | C606 table byte for byte (`0x420322b8` in the vendor image, per c606-oss) | none |
| Backlight | GPIO45 LEDC | GPIO45 LEDC | none |
| GPIO43/44 | unused | plain outputs **driven high** by the vendor | mirror it before panel init |
| Touch | none | I2C0 SDA 21 / SCL 12, 400 kHz; **CST328 at 0x5A** (FT6336 at 0x38 on other revisions) | `firmware/src/touch.rs`, polled every 20 ms (no interrupt line); `crates/gesture` |
| nRF | UART2 42/41 115200 | same; firmware 1.8.17 on the c606-oss unit | none |
| GNSS | UART0 1/0, 921600 | same pins, **115200** at boot (c606-oss auto-baud) | probe the rate |
| Keys | 3 | 3 per c606-oss (the vendor image carries the 5-key code of the C706 too, as the C606 image does) | none |
| Other | — | Wi-Fi features (`WifiList.config`), voice prompts (`/sdcard/AUDIO`), compass calibration UI, USB mass storage (TinyUSB MSC on the eMMC), FTP page | none needed; a codec / magnetometer is not proven by strings |

## Chip, security, flash

- USB `303a:1001`, `/dev/ttyACM0`, MAC **7c:4f:ad:15:60:b0**. ESP32-S3 (QFN56) rev v0.2, 240 MHz, 40 MHz crystal.
- eFuses (`dump/cc700pro/efuse_summary.txt`): flash encryption off, secure boot off, all key purposes `USER`,
  download mode, USB-Serial/JTAG and pad JTAG enabled. esptool reaches the ROM loader with the vendor running.
- Full dump: `esptool -p /dev/ttyACM0 -b 921600 read-flash 0 ALL dump/cc700pro/flash_full_16MB_cc700pro_20261118.bin`
  (99 s, with the stub, in one go: c606-oss saw the stub fail at 0x5BE000 on its unit). The only way back to stock.
- Bootloader and partition table differ from the CC700's (0x0..0x8C00 not equal).
- Used blocks: `nvs` 3 of 4, `coredump` empty, `ota_0` up to 0x738000 (7.1 MB image), `ota_1` and 0xFC0000.. blank.

| Name | Offset | Size | Content |
|---|---|---|---|
| nvs | 0x009000 | 16K | `Res1Page11`, BT keys, `cal_data` |
| otadata | 0x00d000 | 8K | entry 0 seq 1 state 2 (same bytes as the CC700 factory one), entry 1 blank → ota_0 |
| phy_init | 0x00f000 | 4K | |
| coredump | 0x010000 | 64K | empty |
| ota_0 | 0x020000 | 8000K | `CC700Pro_V1.712-dirty`, Apr 2 2026 13:04:37, IDF `423e6536`, project `Project` |
| ota_1 | 0x7f0000 | 8000K | **empty** |

## Factory data (NVS `Res1Page11`)

`0d 11 81 01 88 00 86 01 "CC700P"`: SpuVersion 0x110d, bytes 2..4 0x0181 (as the CC700), ManuID 136, **SPU ID 390**.
`crates/identity` reads the model from bytes 8..13 only, so it takes this unit for a CC700.

## Vendor firmware

- 24 898 strings (CC700: ~27 800, but the Pro image is 7.1 MB against ~4 MB): a newer code base, twice the
  identifiers. New over the CC700 image: SDMMC + FATFS (`esp_vfs_fat_sdmmc_mount`, `/sdcard/...` tree: `FITS`, `MAP`,
  `AUDIO`, `EPHEMERIS`, `CONFIG`, `ROUTE`, `NAVIGATION`...), TinyUSB MSC, I2C manager + `touch_driver_read` +
  `GetTPUpdateFile`, `_CommonKeyA..E` callbacks, compass calibration pages, voice prompt / sound settings, group
  ride, DJI Action remote, Wi-Fi HTTP downloads (maps, weather, AGNSS), PikaScript.
- The panel driver is still `mg_esp_lcd_panel_st7789` on `esp_lcd_new_i80_bus`.
- Bootloader log level is off: the boot log stops at the ROM's `entry 0x403c8904`
  (`dump/cc700pro/boot_reset.log`). The app is silent on USB, as on the CC600.

## Live pinout (JTAG)

`tools/reverse/read_pins.py` on this unit, vendor firmware running (same command as in [CC700.md](CC700.md), output
in `dump/cc700pro/pins_live.txt`). It matches c606-oss's reading and the table above:

- LCD: **only `LCD_DATA_OUT0..7` are routed**: D0..D7 = 4, 38, 5, 48, 6, 47, 7, 11. CS 2, PCLK (WR) 3, DC 40,
  GPIO39 (RD) driven high. GPIO 8, 9, 10 are unused; 33..37 are on IO_MUX function 4 (octal PSRAM). A 16-bit bus is
  physically impossible here: the CC600's bus uses 33..37 for data.
- Backlight GPIO45 (LEDC). GPIO43 / 44: plain GPIO outputs driven high.
- I2C0: SDA 21, SCL 12 (open drain, pull-ups). SDMMC slot 2 signals: CLK 13, CMD 14, D0 16, D1 17, D2 18, D3 15.
- UART0 (GNSS) TX 1 / RX 0 at **~115200**; UART2 (nRF) TX 42 / RX 41 at 115200.
- LCD_CAM registers: `e0000484 00000800 00000000 00c00000 00c00000 65002000 14000016 ...` (CC600 values in
  [pins_live.txt](pins_live.txt) for comparison).

## First run of our firmware (2026-11-18)

Build `cargo build --release --features cc700pro` at the time (since then one image for all boards), image 1.48 MB,
written by `tools/flash.py` into ota_1 (vendor kept in ota_0, its otadata saved in `dump/7c4fad1560b0/`). Boot log
`dump/cc700pro/first_boot_ours.log`:

- `PSRAM initialized successfully in Octal SPI mode`, 8 MB (AP, 64 Mbit × 2 dies reported as 8388608 bytes), 40 MHz;
- panel up on the 8-bit bus, picture right (checked by eye: colours and orientation), splash 128 ms and ride page
  ~102 ms to draw, the same as the CC600 (framebuffer drawing, not the flush);
- `device: Cc700Pro, Bluetooth name OpenCC700P 60B0`;
- storage in the tail of ota_1 (step 1, since moved to the eMMC): blank, formatted, 1358 / 1360 blocks free;
- nRF: power-on reason 4, charging screen on USB until the sensor stream starts, as on the CC600; a long press of
  key 0 wakes it up and all three keys drive the UI (checked by hand);
- GNSS at 115200: 159 sentences in 7 s, no bad checksum, `PAIR` acknowledged.

Not checked yet: an outdoor fix, the barometer / light stream after a long press of key 0, BLE with the app, a ride.
`tools/pull_rides.py` and `tests/hil/dut.py` still read the CC600's storage address.

## Storage on the eMMC (2026-11-18)

Our littlefs moved from the tail of ota_1 to a file of the vendor's eMMC, with the CC600's geometry (1950 blocks of
4 KiB): one littlefs type for every board, the step before a single image.

- **Driver** (`firmware/src/emmc.rs`): blocking, on the esp-hal SDMMC host, slot 1, 4 bits at 20 MHz. Card init
  CMD0, CMD1 (sector addressing), CMD2, CMD3, CMD7, EXT_CSD, SWITCH to 4 bits: 17 ms. 1 MB read in 128 ms
  (~8 MB/s). The host's DMA does not reach PSRAM on the S3: transfers go through 4 KiB in internal RAM.
- **Card**: `MT3204`, 7 476 480 sectors (3650 MB). **FAT32 without a partition table** (`MSDOS5.0`, FatFs):
  512-byte sectors, **4 KiB clusters** (= our littlefs blocks), 1812 reserved sectors, 2 FATs of 7286 sectors, data
  from sector 16384, root directory at cluster 2.
- **Our file**: `OPENCC60.LFS` in the root directory, 7 987 200 bytes, contiguous clusters, made by the firmware
  at its first boot (`crates/fat32`, `create`) then formatted. At each boot: the boot sector, a FAT check (FAT[0]
  holds the media byte, so the sector addressing is right), the directory entry and the cluster chain: ready in
  21 ms. littlefs reads and writes the clusters in place; partial sectors are read, patched and written back;
  "erase" writes 0xFF.
- **What we write on the vendor's volume**: once, the chain in both FAT copies (first copy entirely, then the
  second), the FSInfo counters, one directory entry. Never anything else. `crates/fat32` is tested on `mkfs.fat`
  images filled with mtools: `fsck.fat -n` clean, the other files read back unchanged, a make cut in the first
  copy undone from the second.
- **Incident on the first make**: esp-hal waits for the end of a write a bounded number of register reads (tens of
  ms) and reported `Timeout` while the eMMC was still programming. The make stopped after one FAT sector (sector 36
  of the first copy, 33 entries; the old code then still alternated the copies). Fixed: a timeout after a write is
  followed by CMD13 polls until the card is ready (1 s at most). At the next boot the two FAT copies were compared
  (only sector 36 differed, all extra entries in the first copy), that sector was put back from the second copy,
  then the file was made. Logs in `dump/cc700pro/emmc_*.log`.
- Checked: made, formatted, found again after a reset, settings saved and read back after a reset.
  Not yet: a ride, the vendor firmware reading the volume after our make (it should only see one more file),
  `fsck.fat` on the real card (needs the vendor's USB storage mode).

## Porting plan

What esp-hal 1.2.2 (our version) already offers: `PsramMode::OctalSpi`, the LCD_CAM i8080 driver with 8-bit buses,
and an **SDMMC host driver** for the S3 (`esp_hal::sdmmc`, unstable). We use its blocking calls directly
(`firmware/src/emmc.rs`); the `sdio` 0.5 crate's eMMC init is async only.

Done: 1, 2, 3 (then replaced by 4), 4, 5, 6, one image for every board (checked on the CC700 Pro and in the
CC600 emulator tests, 2026-11-18) and the touch part of 7 (2026-11-19). Next: the rest of 7, then a ride.

1. **Board selection** (`firmware/src/board.rs`): PSRAM mode, panel bus width and pins, GPIO43/44 high, GNSS rate,
   storage place. First a cargo feature `cc700pro`; now told at boot from the eFuse PSRAM capacity (`PSRAM_CAP`:
   1 = 8 MB = CC700 Pro, 2 = 2 MB = CC600 / CC700), readable before anything is set up, and checked against the
   factory data (a warning when they disagree). One image, `opencc600-firmware`, for every board.
2. **Panel**: `panel.rs` sends one pixel per bus clock on 16 bits; on 8 bits each pixel is two bus cycles, high byte
   first (byte-swap the framebuffer words or the DMA buffer), and a full frame takes twice as long: measure the flush
   at the panel clock we use.
3. **Storage, step 1 (no new driver)**: littlefs on the tail of ota_1 (1360 blocks). Replaced by step 4: littlefs
   fixes its block count at build time, and a single image needs the same count on every board.
4. **Storage, step 2 (eMMC)**: a littlefs image held in one file on the FAT volume (`OPENCC60.LFS`, see *Storage on
   the eMMC*), with a littlefs `Storage` that reads and writes that file's sectors. The crates (`ride-store`,
   `atlas-store`, `recorder`) keep their littlefs API; the vendor's files and its USB storage mode stay.
5. **Identity**: SPU ID 390 → `Model::Cc700Pro`, name `OpenCC700P XXXX` (test the SPU ID, not the name prefix).
6. **Flash tool**: the CC700 Pro layout (`ota_1` 0x7F0000, 0x7D0000; no `storage` partition to back up or
   erase; the image may take a whole slot).
7. **Touch** (CST328): done, a tap on a key's label clicks that key; swipes and long presses are only logged.
   **Later**: nRF frames to re-check (version, light tags, any IMU frames), as
   for the CC700.
