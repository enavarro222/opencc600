//! Our littlefs and the place it lives in: the `storage` flash partition (CC600 / CC700), or one file on the vendor's
//! FAT32 eMMC (CC700 Pro, `OPENCC60.LFS` in its root directory, docs/CC700PRO.md). Both have the same 1950 blocks
//! of 4 KiB, so one littlefs type serves both boards.
//!
//! The flash partition is ours (docs/PRODUCT.md, storage decision): the vendor's content is backed up in dump/ and
//! goes back with `tools/flash.py --restore-vendor --storage`. On the eMMC, only our file is written: the vendor's
//! files stay as they are. [`open`] formats only a blank (erased) partition or a file just made, never one that
//! fails to mount for another reason.

use alloc::boxed::Box;
#[cfg(feature = "cc700pro")]
use alloc::vec::Vec;

use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};
use esp_storage::FlashStorage;
use littlefs2::consts::{U32, U256};
use littlefs2::driver::Storage;
use littlefs2::fs::{Allocation, Filesystem};
use littlefs2::io::{Error, Result};

/// The flash partition (data/0x83), checked against the device partition table by tools/flash.py.
pub const OFFSET: u32 = 0x86_0000;
/// 1950 blocks, the CC600 partition's size; the eMMC file has the same.
pub const SIZE: usize = 0x79_E000;
pub const BLOCK: usize = 4096;

pub enum Partition<'d> {
    Flash(FlashStorage<'d>),
    #[cfg(feature = "cc700pro")]
    Emmc(EmmcFile<'d>),
}

impl<'d> Partition<'d> {
    pub fn flash(flash: FlashStorage<'d>) -> Self {
        Partition::Flash(flash)
    }

    /// Both superblock blocks fully erased (or a file just made): nothing to lose by formatting.
    fn is_blank(&mut self) -> Result<bool> {
        #[cfg(feature = "cc700pro")]
        if let Partition::Emmc(file) = self
            && file.fresh
        {
            return Ok(true);
        }
        let mut buf = [0u8; 256];
        for off in (0..2 * BLOCK).step_by(buf.len()) {
            self.read(off, &mut buf)?;
            if buf.iter().any(|&b| b != 0xFF) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Mounts the partition; formats it first if (and only if) it is blank. Returns whether it was formatted.
pub fn open<'a, 'd>(
    alloc: &'a mut Box<Allocation<Partition<'d>>>,
    partition: &'a mut Partition<'d>,
) -> Result<(Filesystem<'a, Partition<'d>>, bool)> {
    let formatted = if Filesystem::is_mountable(partition) {
        false
    } else if partition.is_blank()? {
        Filesystem::format(partition)?;
        true
    } else {
        return Err(Error::CORRUPTION);
    };
    Ok((Filesystem::mount(alloc, partition)?, formatted))
}

impl Storage for Partition<'_> {
    /// 4 KiB blocks = flash sectors (the vendor used the same geometry) = the eMMC's FAT clusters.
    const BLOCK_SIZE: usize = BLOCK;
    const BLOCK_COUNT: usize = SIZE / BLOCK;
    const READ_SIZE: usize = 16;
    const WRITE_SIZE: usize = 16;
    type CACHE_SIZE = U256;
    /// In u64 words: 32 × 64 = 2048 blocks, the whole partition, for 256 bytes of RAM. Each time this window runs
    /// out littlefs walks the whole file system: with 256 blocks, a full partition took 8 walks per failed write.
    type LOOKAHEAD_SIZE = U32;
    /// Wear levelling: move a metadata pair after this many erases (littlefs recommends 100..1000).
    const BLOCK_CYCLES: isize = 500;

    fn read(&mut self, off: usize, buf: &mut [u8]) -> Result<usize> {
        match self {
            Partition::Flash(flash) => {
                ReadNorFlash::read(flash, OFFSET + off as u32, buf).map_err(|_| Error::IO)?;
            }
            #[cfg(feature = "cc700pro")]
            Partition::Emmc(file) => file.read(off, buf)?,
        }
        Ok(buf.len())
    }

    fn write(&mut self, off: usize, data: &[u8]) -> Result<usize> {
        match self {
            Partition::Flash(flash) => {
                NorFlash::write(flash, OFFSET + off as u32, data).map_err(|_| Error::IO)?;
            }
            #[cfg(feature = "cc700pro")]
            Partition::Emmc(file) => file.write(off, data)?,
        }
        Ok(data.len())
    }

    fn erase(&mut self, off: usize, len: usize) -> Result<usize> {
        match self {
            Partition::Flash(flash) => {
                let from = OFFSET + off as u32;
                NorFlash::erase(flash, from, from + len as u32).map_err(|_| Error::IO)?;
            }
            #[cfg(feature = "cc700pro")]
            Partition::Emmc(file) => file.erase(off, len)?,
        }
        Ok(len)
    }
}

/// Our littlefs as a file of the eMMC's FAT32 volume: its clusters, read and written in place. The FAT is only read
/// once its clusters are known (and written once, by [`EmmcFile::open`], when the file does not exist yet).
#[cfg(feature = "cc700pro")]
pub struct EmmcFile<'d> {
    emmc: crate::emmc::Emmc<'d>,
    /// First sector of each cluster of the file, in file order.
    clusters: Vec<u32>,
    sectors_per_cluster: usize,
    /// Made at this boot: its content is whatever the clusters held, format it.
    pub fresh: bool,
    /// One sector, for the partial sectors of a read or a write (littlefs works in 16-byte units).
    sector: Box<[u8; crate::emmc::SECTOR]>,
}

#[cfg(feature = "cc700pro")]
mod emmc_file {
    use alloc::boxed::Box;

    use super::*;
    use crate::emmc::{Emmc, SECTOR};

    /// Our file in the root directory.
    pub const NAME: &[u8; 11] = b"OPENCC60LFS";
    /// The date of the directory entry when we make it (2026-01-01, the RTC is not read this early).
    const DATE: u16 = (46 << 9) | (1 << 5) | 1;

    struct Disk<'a, 'd>(&'a mut Emmc<'d>);

    impl fat32::Disk for Disk<'_, '_> {
        type Error = crate::emmc::Error;
        fn read(&mut self, sector: u32, buf: &mut [u8]) -> core::result::Result<(), Self::Error> {
            self.0.read(sector, buf)
        }
        fn write(&mut self, sector: u32, buf: &[u8]) -> core::result::Result<(), Self::Error> {
            self.0.write(sector, buf)
        }
    }

    /// Undo a cut [`fat32::create`] (FAT sectors only in the first copy) before making the file again. Off: report
    /// what differs and make nothing. Seen once on the device (2026-11-18): a make stopped by a busy timeout had
    /// written one sector of the first copy (33 entries), and nothing else differed.
    const REPAIR: bool = true;

    #[derive(Debug)]
    pub enum OpenError {
        Fat(fat32::Error<crate::emmc::Error>),
        /// Our file is there with another size, or clusters of another size than our blocks.
        Size(u32),
        /// The FAT copies differ (the first ones listed): not made, nothing written.
        FatCopiesDiffer(Vec<fat32::Mismatch>),
    }

    impl From<fat32::Error<crate::emmc::Error>> for OpenError {
        fn from(e: fat32::Error<crate::emmc::Error>) -> Self {
            OpenError::Fat(e)
        }
    }

    impl<'d> EmmcFile<'d> {
        /// Finds `OPENCC60.LFS` on the volume, or makes it (contiguous clusters) when it is not there.
        pub fn open(mut emmc: Emmc<'d>) -> core::result::Result<Self, OpenError> {
            let mut disk = Disk(&mut emmc);
            let v = fat32::Volume::open(&mut disk)?;
            let cluster = v.cluster_bytes() as usize;
            if cluster > BLOCK * 16 || !SIZE.is_multiple_of(cluster) {
                return Err(OpenError::Size(cluster as u32));
            }
            let count = SIZE / cluster;
            let (entry, fresh) = match fat32::find(&mut disk, &v, NAME)? {
                Some(e) if e.size as usize == SIZE => (e, false),
                Some(e) => return Err(OpenError::Size(e.size)),
                None => {
                    // a cut (or failed) earlier make may have left clusters in the first FAT copy only
                    let differ = fat32::mismatches(&mut disk, &v, 64)?;
                    if !differ.is_empty() {
                        if !REPAIR || differ.len() == 64 || !differ.iter().all(|m| m.extra_in_first) {
                            return Err(OpenError::FatCopiesDiffer(differ));
                        }
                        let sectors: Vec<u32> = differ.iter().map(|m| m.sector).collect();
                        log::warn!("emmc: first FAT copy put back from the second, sectors {sectors:?}");
                        fat32::restore_first_copy(&mut disk, &v, &sectors)?;
                    }
                    (fat32::create(&mut disk, &v, NAME, count as u32, DATE)?, true)
                }
            };
            let chain = v.chain(&mut disk, entry.first_cluster, count)?;
            if chain.len() != count {
                return Err(OpenError::Fat(fat32::Error::BadChain));
            }
            Ok(EmmcFile {
                emmc,
                clusters: chain.iter().map(|&c| v.cluster_sector(c)).collect(),
                sectors_per_cluster: v.sectors_per_cluster as usize,
                fresh,
                sector: Box::new([0; SECTOR]),
            })
        }

        /// Disk sector of the file's sector `n`, and how many sectors follow it on the disk in the same cluster.
        fn locate(&self, n: usize) -> (u32, usize) {
            let (c, within) = (n / self.sectors_per_cluster, n % self.sectors_per_cluster);
            (self.clusters[c] + within as u32, self.sectors_per_cluster - within)
        }

        pub(super) fn read(&mut self, off: usize, buf: &mut [u8]) -> Result<()> {
            let mut done = 0;
            while done < buf.len() {
                let pos = off + done;
                let (n, within) = (pos / SECTOR, pos % SECTOR);
                let (lba, run) = self.locate(n);
                let left = buf.len() - done;
                if within == 0 && left >= SECTOR {
                    // whole sectors, as many as follow on the disk
                    let len = (left / SECTOR).min(run) * SECTOR;
                    self.emmc.read(lba, &mut buf[done..done + len]).map_err(|_| Error::IO)?;
                    done += len;
                } else {
                    let len = left.min(SECTOR - within);
                    self.emmc.read(lba, &mut self.sector[..]).map_err(|_| Error::IO)?;
                    buf[done..done + len].copy_from_slice(&self.sector[within..within + len]);
                    done += len;
                }
            }
            Ok(())
        }

        /// Partial sectors are read, patched and written back: the eMMC writes a sector at once, so a cut keeps the
        /// sector's old content or the new one.
        pub(super) fn write(&mut self, off: usize, data: &[u8]) -> Result<()> {
            let mut done = 0;
            while done < data.len() {
                let pos = off + done;
                let (n, within) = (pos / SECTOR, pos % SECTOR);
                let (lba, run) = self.locate(n);
                let left = data.len() - done;
                if within == 0 && left >= SECTOR {
                    let len = (left / SECTOR).min(run) * SECTOR;
                    self.emmc.write(lba, &data[done..done + len]).map_err(|_| Error::IO)?;
                    done += len;
                } else {
                    let len = left.min(SECTOR - within);
                    self.emmc.read(lba, &mut self.sector[..]).map_err(|_| Error::IO)?;
                    self.sector[within..within + len].copy_from_slice(&data[done..done + len]);
                    self.emmc.write(lba, &self.sector[..]).map_err(|_| Error::IO)?;
                    done += len;
                }
            }
            Ok(())
        }

        /// As a flash erase: the bytes read 0xFF afterwards (littlefs does not need it, the blank check does).
        pub(super) fn erase(&mut self, off: usize, len: usize) -> Result<()> {
            static ONES: [u8; BLOCK] = [0xFF; BLOCK];
            for at in (off..off + len).step_by(BLOCK) {
                self.write(at, &ONES[..BLOCK.min(off + len - at)])?;
            }
            Ok(())
        }
    }
}

#[cfg(feature = "cc700pro")]
pub use emmc_file::{NAME as EMMC_FILE, OpenError};

// C library functions littlefs uses to split paths, not provided by littlefs2's `c-stubs` (no libc here).

/// # Safety
/// `s` and `accept` must be NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strspn(s: *const u8, accept: *const u8) -> usize {
    // SAFETY: both are NUL-terminated (caller contract).
    unsafe { span(s, accept, true) }
}

/// # Safety
/// `s` and `reject` must be NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn strcspn(s: *const u8, reject: *const u8) -> usize {
    // SAFETY: both are NUL-terminated (caller contract).
    unsafe { span(s, reject, false) }
}

/// Length of the prefix of `s` whose bytes are all in `set` (`inside`) or all out of it (`!inside`).
unsafe fn span(s: *const u8, set: *const u8, inside: bool) -> usize {
    // SAFETY: NUL-terminated strings, read up to their terminator only.
    let set = unsafe { core::ffi::CStr::from_ptr(set.cast()) }.to_bytes();
    let s = unsafe { core::ffi::CStr::from_ptr(s.cast()) }.to_bytes();
    s.iter().take_while(|b| set.contains(b) == inside).count()
}
