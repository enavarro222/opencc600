//! What differs between the boards, told at boot: one image runs on all of them.
//!
//! - [`Board::Cc600`]: the CC600 / CC700 board (docs/CC700.md: the same board);
//! - [`Board::Cc700Pro`]: the GEOID CC700 Pro, a Magene C606 Pro (docs/CC700PRO.md): 8 MB octal PSRAM, ST7789 on an
//!   8-bit bus, no `storage` partition (our littlefs in a file of its eMMC), GNSS at 115200.
//!
//! The PSRAM and the panel pins must be set up before anything else, so the board comes from the eFuses, readable at
//! once: the PSRAM capacity Espressif burns into the chip (2 MB on the CC600 / CC700, 8 MB on the CC700 Pro). The
//! vendor's factory data (crates/identity) then only confirms it.

use esp_hal::efuse;
use esp_hal::psram::{FlashFreq, PsramConfig, PsramMode, PsramSize, SpiRamFreq};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Board {
    Cc600,
    Cc700Pro,
}

impl Board {
    /// From the eFuse PSRAM capacity (`PSRAM_CAP_3 << 2 | PSRAM_CAP`, as espefuse reads it): 1 is 8 MB, the CC700
    /// Pro; anything else (2 is 2 MB) the CC600 / CC700.
    pub fn detect() -> Self {
        let cap: u8 = efuse::read_field_le(efuse::PSRAM_CAP);
        let cap3 = efuse::read_bit(efuse::PSRAM_CAP_3);
        if cap == 1 && !cap3 { Board::Cc700Pro } else { Board::Cc600 }
    }

    pub fn name(self) -> &'static str {
        match self {
            Board::Cc600 => "CC600 / CC700",
            Board::Cc700Pro => "CC700 Pro",
        }
    }

    pub fn psram(self) -> PsramConfig {
        let base = PsramConfig {
            mode: PsramMode::Auto,
            size: PsramSize::AutoDetect,
            core_clock: None,
            flash_frequency: FlashFreq::FlashFreq80m,
            ram_frequency: SpiRamFreq::Freq40m,
        };
        match self {
            // 2 MB embedded quad PSRAM (AP_3v3); set explicitly, `Auto` probes octal first. 80 MHz like the vendor
            // (`CONFIG_SPIRAM_SPEED_80M`); the esp-hal default is 40 MHz.
            Board::Cc600 => PsramConfig { mode: PsramMode::QuadSpi, ram_frequency: SpiRamFreq::Freq80m, ..base },
            // 8 MB embedded octal PSRAM (AP_3v3). 40 MHz: esp-hal does not tune the MSPI timing, which ESP-IDF needs
            // above that for an octal PSRAM.
            Board::Cc700Pro => PsramConfig { mode: PsramMode::OctalSpi, ..base },
        }
    }

    /// The Airoha AG3352Q's rate on UART0: 921600 as the vendor runs it on the C606 (c606-oss), 115200 where the
    /// CC700 Pro's vendor leaves it (UART0 divider read over JTAG, docs/CC700PRO.md).
    pub fn gnss_baud(self) -> u32 {
        match self {
            Board::Cc600 => 921_600,
            Board::Cc700Pro => 115_200,
        }
    }

    /// 16 data lines (one pixel per bus clock), or 8 on the CC700 Pro (D0..D7 = GPIO 4, 38, 5, 48, 6, 47, 7, 11: two
    /// bus clocks a pixel, high byte first).
    pub fn panel_bus_16(self) -> bool {
        self == Board::Cc600
    }

    /// A touch panel (I2C0, `crate::touch`).
    pub fn has_touch(self) -> bool {
        self == Board::Cc700Pro
    }

    /// Our littlefs in a file of the eMMC ([`crate::storage::EmmcFile`]), not in the `storage` flash partition.
    pub fn storage_on_emmc(self) -> bool {
        self == Board::Cc700Pro
    }
}
