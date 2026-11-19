//! The CC700 Pro's touch panel controller on I2C0 (SDA GPIO21, SCL GPIO12, 400 kHz, internal pull-ups; no reset
//! or interrupt line), polled. Probed like the vendor firmware (c606-oss `main/touch.c`): FocalTech FT6336 at 0x38,
//! then Hynitron CST328 at 0x5A (the CC700 Pro's). Points map 1:1 onto the 240x320 panel.

use esp_hal::Blocking;
use esp_hal::i2c::master::{Config, I2c};
use esp_hal::peripherals::{GPIO12, GPIO21, I2C0};
use esp_hal::time::Rate;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    Ft6336,
    Cst328,
}

pub struct Touch {
    i2c: I2c<'static, Blocking>,
    pub chip: Chip,
}

const FT6336: u8 = 0x38;
const CST328: u8 = 0x5A;

impl Touch {
    /// The controller found on the bus, or `None`.
    pub fn probe(i2c: I2C0<'static>, sda: GPIO21<'static>, scl: GPIO12<'static>) -> Option<Self> {
        let mut i2c =
            I2c::new(i2c, Config::default().with_frequency(Rate::from_khz(400))).ok()?.with_sda(sda).with_scl(scl);
        let mut b = [0u8; 4];
        // FT6336: vendor id register, then normal mode
        if i2c.write_read(FT6336, &[0xA8], &mut b[..1]).is_ok() {
            i2c.write(FT6336, &[0x00, 0x00]).ok()?;
            return Some(Touch { i2c, chip: Chip::Ft6336 });
        }
        // CST328: 16-bit registers, its information at 0xD045
        if i2c.write_read(CST328, &[0xD0, 0x45], &mut b).is_ok() {
            log::info!("touch: CST328 at 0x5A: {:02x?}", b);
            return Some(Touch { i2c, chip: Chip::Cst328 });
        }
        None
    }

    /// The finger's point, if one is down.
    pub fn read(&mut self) -> Option<(u16, u16)> {
        let mut b = [0u8; 7];
        match self.chip {
            Chip::Ft6336 => {
                // 0x02: [count, XH, XL, YH, YL]
                self.i2c.write_read(FT6336, &[0x02], &mut b[..5]).ok()?;
                (b[0] & 0x0F == 1).then(|| {
                    (u16::from(b[1] & 0x0F) << 8 | u16::from(b[2]), u16::from(b[3] & 0x0F) << 8 | u16::from(b[4]))
                })
            }
            Chip::Cst328 => {
                // 0xD000: 7 bytes [state, XH, YH, XL << 4 | YL, ?, fingers, 0xAB], a finger down when the low
                // nibble of the state is 6; then acknowledged (0xD000 = 0xAB). Checked on the CC700 Pro: x 0..240,
                // y 0..320, the origin top left like the panel.
                let ok = self.i2c.write_read(CST328, &[0xD0, 0x00], &mut b).is_ok();
                let _ = self.i2c.write(CST328, &[0xD0, 0x00, 0xAB]);
                (ok && b[0] & 0x0F == 6).then(|| {
                    (u16::from(b[1]) << 4 | u16::from(b[3] >> 4), u16::from(b[2]) << 4 | u16::from(b[3] & 0x0F))
                })
            }
        }
    }
}
