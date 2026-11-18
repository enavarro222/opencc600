//! What differs between the boards, picked at build time.
//!
//! - default: the CC600 / CC700 board (docs/CC700.md: the same board);
//! - feature `cc700pro`: the GEOID CC700 Pro, a Magene C606 Pro (docs/CC700PRO.md): 8 MB octal PSRAM, ST7789 on an
//!   8-bit bus, no `storage` partition (our littlefs in a file of its eMMC), GNSS at 115200.
//!
//! The PSRAM mode and the panel pins are needed before anything can read the factory data, hence a build feature
//! rather than a switch at run time.

use esp_hal::psram::{PsramConfig, PsramMode, SpiRamFreq};

#[cfg(not(feature = "cc700pro"))]
mod imp {
    use super::*;

    /// 2 MB embedded quad PSRAM (AP_3v3); set explicitly, `Auto` probes octal first. 80 MHz like the vendor
    /// (`CONFIG_SPIRAM_SPEED_80M`); the esp-hal default is 40 MHz.
    pub const PSRAM: PsramConfig =
        PsramConfig { mode: PsramMode::QuadSpi, ram_frequency: SpiRamFreq::Freq80m, ..PSRAM_DEFAULT };

    /// Our littlefs in the `storage` flash partition ([`crate::storage::OFFSET`]).
    pub const STORAGE_ON_EMMC: bool = false;

    /// Airoha AG3352Q on UART0, as the vendor runs it on the C606 (c606-oss).
    pub const GNSS_BAUD: u32 = 921_600;

    /// 16 data lines: one pixel per bus clock.
    pub const PANEL_BUS_16: bool = true;
}

#[cfg(feature = "cc700pro")]
mod imp {
    use super::*;

    /// 8 MB embedded octal PSRAM (eFuse `PSRAM_CAP` 8M, AP_3v3). 40 MHz: esp-hal does not tune the MSPI timing,
    /// which ESP-IDF needs above that for an octal PSRAM.
    pub const PSRAM: PsramConfig =
        PsramConfig { mode: PsramMode::OctalSpi, ram_frequency: SpiRamFreq::Freq40m, ..PSRAM_DEFAULT };

    /// No `storage` partition on this board (two 8000K OTA slots): our littlefs is a file on the vendor's FAT32 eMMC
    /// ([`crate::storage::EmmcFile`]).
    pub const STORAGE_ON_EMMC: bool = true;

    /// The rate the vendor leaves the receiver at (UART0 divider read over JTAG, docs/CC700PRO.md).
    pub const GNSS_BAUD: u32 = 115_200;

    /// 8 data lines (D0..D7 = GPIO 4, 38, 5, 48, 6, 47, 7, 11): two bus clocks a pixel, high byte first.
    pub const PANEL_BUS_16: bool = false;
}

pub use imp::*;

/// Board name for the logs.
pub const NAME: &str = if cfg!(feature = "cc700pro") { "CC700 Pro" } else { "CC600 / CC700" };

const PSRAM_DEFAULT: PsramConfig = PsramConfig {
    mode: PsramMode::Auto,
    size: esp_hal::psram::PsramSize::AutoDetect,
    core_clock: None,
    flash_frequency: esp_hal::psram::FlashFreq::FlashFreq80m,
    ram_frequency: SpiRamFreq::Freq40m,
};
