//! The CC700 Pro's on-board eMMC (docs/CC700PRO.md), blocking, on the esp-hal SDMMC host.
//!
//! Wiring read over JTAG from the running vendor firmware: SDMMC slot 1, CLK 13, CMD 14, D0 16, D1 17, D2 18, D3 15,
//! internal pull-ups, 4-bit bus. c606-oss runs it at 20 MHz (40 MHz with high speed timing); 20 MHz on 4 lines is
//! ~10 MB/s, far more than we need.
//!
//! The host's DMA reaches internal RAM only (not PSRAM on the S3): every transfer goes through [`Bounce`], a few
//! sectors in internal RAM.

use esp_hal::Blocking;
use esp_hal::dma::aligned::DmaAlignedMut;
use esp_hal::sdmmc::{BlockingError, BusWidth, CommandFlags, ResponseLen, Slot};
use esp_hal::time::{Duration, Instant};

pub const SECTOR: usize = 512;
/// Sectors moved per transfer (the size of the bounce buffer in internal RAM).
const BOUNCE_SECTORS: usize = 8;
/// Identification clock (the spec's maximum is 400 kHz), then the data clock.
const INIT_HZ: u32 = 400_000;
const DATA_HZ: u32 = 20_000_000;
const RCA: u32 = 1;

#[derive(Debug, Clone, Copy)]
pub enum Error {
    Host(BlockingError),
    /// CMD1 never reported the card ready.
    NotReady,
    /// Busy after a write for too long.
    Busy,
    /// Outside the card.
    Range,
}

impl From<BlockingError> for Error {
    fn from(e: BlockingError) -> Self {
        Error::Host(e)
    }
}

/// 4-byte aligned, as the host's DMA wants in internal RAM.
#[repr(C, align(4))]
struct Bounce([u8; BOUNCE_SECTORS * SECTOR]);

pub struct Emmc<'d> {
    slot: Slot<'d, 1, Blocking>,
    bounce: &'static mut Bounce,
    /// Card size in sectors (EXT_CSD `SEC_COUNT`).
    pub sectors: u32,
    /// Card identification register, for the log.
    pub cid: [u32; 4],
}

fn flags() -> CommandFlags {
    CommandFlags { wait_complete: true, ..Default::default() }
}

fn busy() -> CommandFlags {
    CommandFlags { wait_complete: true, busy: true, ..Default::default() }
}

impl<'d> Emmc<'d> {
    /// Identifies the card (CMD0, CMD1, CMD2, CMD3, CMD7), reads its EXT_CSD and switches it to the 4-bit bus.
    /// `slot` must have CLK, CMD and DAT0..3 connected. Takes the bounce buffer: call once.
    pub fn new(mut slot: Slot<'d, 1, Blocking>) -> Result<Self, Error> {
        static BOUNCE: static_cell::StaticCell<Bounce> = static_cell::StaticCell::new();
        let bounce = BOUNCE.init(Bounce([0; BOUNCE_SECTORS * SECTOR]));
        slot.set_bus_low_level(BusWidth::Bit1, INIT_HZ).map_err(|_| Error::Host(BlockingError::Busy))?;
        slot.send_init_sequence()?;
        slot.command_blocking(0, 0, ResponseLen::None, false, flags())?;
        // SEND_OP_COND: sector addressing, 2.7..3.6 V, until the card leaves its busy state (~1 s at most)
        let t0 = Instant::now();
        loop {
            let ocr = slot.command_blocking(1, 0x40FF_8080, ResponseLen::Short, false, flags())?[0];
            if ocr & 0x8000_0000 != 0 {
                break;
            }
            if t0.elapsed() > Duration::from_millis(1500) {
                return Err(Error::NotReady);
            }
        }
        let cid = slot.command_blocking(2, 0, ResponseLen::Long, false, flags())?;
        slot.command_blocking(3, RCA << 16, ResponseLen::Short, true, flags())?;
        slot.command_blocking(7, RCA << 16, ResponseLen::Short, true, busy())?;
        let mut emmc = Emmc { slot, bounce, sectors: 0, cid };
        // SEND_EXT_CSD: one 512-byte block; SEC_COUNT at 212..216
        emmc.transfer(8, 0, 1, false)?;
        emmc.sectors = u32::from_le_bytes(emmc.bounce.0[212..216].try_into().unwrap());
        // SWITCH, write byte BUS_WIDTH (183) = 1 (4 bits), then the host follows
        let switched =
            emmc.slot.command_blocking(6, (3 << 24) | (183 << 16) | (1 << 8), ResponseLen::Short, true, busy());
        emmc.after_busy(switched.map(|_| ()))?;
        emmc.slot.set_bus_low_level(BusWidth::Bit4, DATA_HZ).map_err(|_| Error::Host(BlockingError::Busy))?;
        Ok(emmc)
    }

    /// One command with a data phase of `count` sectors through the bounce buffer.
    fn transfer(&mut self, cmd: u8, arg: u32, count: usize, write: bool) -> Result<(), Error> {
        let buf = DmaAlignedMut::new(&mut self.bounce.0[..count * SECTOR]).map_err(|_| Error::Range)?;
        if write {
            let written = self.slot.write_blocks_blocking(cmd, arg, buf, SECTOR as u16, count as u32);
            self.after_busy(written.map(|_| ()))
        } else {
            self.slot.read_blocks_blocking(cmd, arg, buf, SECTOR as u16, count as u32)?;
            Ok(())
        }
    }

    /// After a command that leaves the card busy (a write, a switch): esp-hal waits for the busy signal a bounded
    /// number of register reads (tens of ms) and reports a timeout when the card programs longer, which an eMMC may.
    /// That timeout only means the card is still busy: ask the card until it is done.
    fn after_busy(&mut self, sent: Result<(), BlockingError>) -> Result<(), Error> {
        match sent {
            Ok(()) | Err(BlockingError::Op(esp_hal::sdmmc::Error::Timeout)) => self.wait_ready(),
            Err(e) => Err(e.into()),
        }
    }

    /// SEND_STATUS until the card is in the transfer state, ready for data. Sent without waiting for the data line,
    /// which the card holds while it programs (a status request is allowed then).
    fn wait_ready(&mut self) -> Result<(), Error> {
        let t0 = Instant::now();
        loop {
            let status =
                self.slot.command_blocking(13, RCA << 16, ResponseLen::Short, true, CommandFlags::default())?[0];
            let state = (status >> 9) & 0xF;
            if status & (1 << 8) != 0 && state == 4 {
                return Ok(());
            }
            if t0.elapsed() > Duration::from_millis(1000) {
                return Err(Error::Busy);
            }
        }
    }

    fn check(&self, sector: u32, count: usize) -> Result<(), Error> {
        if count == 0 || sector as u64 + count as u64 > self.sectors as u64 {
            return Err(Error::Range);
        }
        Ok(())
    }

    /// Reads whole sectors from `sector` into `buf` (a multiple of [`SECTOR`] bytes, any memory).
    pub fn read(&mut self, mut sector: u32, buf: &mut [u8]) -> Result<(), Error> {
        self.check(sector, buf.len() / SECTOR)?;
        for chunk in buf.chunks_mut(BOUNCE_SECTORS * SECTOR) {
            let count = chunk.len() / SECTOR;
            // READ_SINGLE_BLOCK / READ_MULTIPLE_BLOCK (the host stops a multiple read itself)
            self.transfer(if count == 1 { 17 } else { 18 }, sector, count, false)?;
            chunk.copy_from_slice(&self.bounce.0[..chunk.len()]);
            sector += count as u32;
        }
        Ok(())
    }

    /// Writes whole sectors from `buf` (a multiple of [`SECTOR`] bytes, any memory) at `sector`.
    pub fn write(&mut self, mut sector: u32, buf: &[u8]) -> Result<(), Error> {
        self.check(sector, buf.len() / SECTOR)?;
        for chunk in buf.chunks(BOUNCE_SECTORS * SECTOR) {
            let count = chunk.len() / SECTOR;
            self.bounce.0[..chunk.len()].copy_from_slice(chunk);
            // WRITE_BLOCK / WRITE_MULTIPLE_BLOCK
            self.transfer(if count == 1 { 24 } else { 25 }, sector, count, true)?;
            sector += count as u32;
        }
        Ok(())
    }
}
