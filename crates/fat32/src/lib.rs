//! Just enough FAT32 to keep one file of fixed size in the root directory of a volume someone else owns.
//!
//! The CC700 Pro keeps the vendor's data on a FAT32 eMMC (no partition table, docs/CC700PRO.md). Our littlefs lives in
//! one file there: [`find`] looks it up, [`create`] makes it once, [`Volume::chain`] lists its clusters so that the
//! file system can read and write them in place. Nothing else of the volume is ever written.
//!
//! [`create`] writes in an order that never harms the existing files: the cluster chain in the first FAT copy, then
//! in the second, then the FSInfo counters, then the directory entry. Cut while the first copy is written, the second
//! copy still has the volume as it was: [`mismatches`] finds the sectors and [`restore_first_copy`] undoes them. Cut
//! later, before the entry, the volume only has lost clusters (`fsck.fat` frees them).
//!
//! Short (8.3) names only, 512-byte sectors only.

#![no_std]
extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

pub const SECTOR: usize = 512;

/// Sector access to the device holding the volume (the volume starts at sector 0).
pub trait Disk {
    type Error;
    /// `buf` is a multiple of [`SECTOR`] bytes.
    fn read(&mut self, sector: u32, buf: &mut [u8]) -> Result<(), Self::Error>;
    fn write(&mut self, sector: u32, buf: &[u8]) -> Result<(), Self::Error>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error<E> {
    Disk(E),
    /// Not a FAT32 volume with 512-byte sectors.
    NotFat32,
    /// A cluster chain leaves the volume, loops or ends early.
    BadChain,
    /// No run of free clusters long enough.
    NoSpace,
    /// No free entry in the root directory's clusters.
    RootFull,
}

impl<E> From<E> for Error<E> {
    fn from(e: E) -> Self {
        Error::Disk(e)
    }
}

const FAT_MASK: u32 = 0x0FFF_FFFF;
const END_OF_CHAIN: u32 = 0x0FFF_FFFF;
/// Entries of 4 bytes per FAT sector.
const PER_SECTOR: u32 = (SECTOR / 4) as u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    pub sectors_per_cluster: u32,
    reserved: u32,
    fats: u32,
    fat_size: u32,
    root_cluster: u32,
    fs_info: u32,
    /// Clusters are numbered 2..cluster_count + 2.
    pub cluster_count: u32,
}

/// A file of the root directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub first_cluster: u32,
    pub size: u32,
}

impl Volume {
    /// Reads the boot sector.
    pub fn open<D: Disk>(disk: &mut D) -> Result<Self, Error<D::Error>> {
        let mut s = [0u8; SECTOR];
        disk.read(0, &mut s)?;
        let u16_at = |i: usize| u32::from(u16::from_le_bytes([s[i], s[i + 1]]));
        let u32_at = |i: usize| u32::from_le_bytes([s[i], s[i + 1], s[i + 2], s[i + 3]]);
        let sectors_per_cluster = u32::from(s[13]);
        let (reserved, fats, fat_size, total) = (u16_at(14), u32::from(s[16]), u32_at(36), u32_at(32));
        let fat32 = s[510..512] == [0x55, 0xAA]
            && u16_at(11) == SECTOR as u32
            && sectors_per_cluster.is_power_of_two()
            && u16_at(17) == 0 // root entries: 0 on FAT32
            && u16_at(22) == 0 // FAT16 size
            && fat_size != 0
            && fats != 0
            && reserved != 0;
        if !fat32 {
            return Err(Error::NotFat32);
        }
        let data = reserved + fats * fat_size;
        let cluster_count = total.checked_sub(data).ok_or(Error::NotFat32)? / sectors_per_cluster;
        // FAT32 by definition has at least 65525 clusters, and its FAT must hold them all
        if cluster_count < 65_525 || (cluster_count + 2).div_ceil(PER_SECTOR) > fat_size {
            return Err(Error::NotFat32);
        }
        let v = Volume {
            sectors_per_cluster,
            reserved,
            fats,
            fat_size,
            root_cluster: u32_at(44),
            fs_info: u16_at(48),
            cluster_count,
        };
        if !v.is_cluster(v.root_cluster) {
            return Err(Error::NotFat32);
        }
        // FAT[0] holds the media byte of the boot sector: the reads land where the FAT is (sector addressing right)
        let media = s[21];
        disk.read(reserved, &mut s)?;
        if u32::from_le_bytes([s[0], s[1], s[2], s[3]]) & FAT_MASK != 0x0FFF_FF00 | u32::from(media) {
            return Err(Error::NotFat32);
        }
        Ok(v)
    }

    pub fn cluster_bytes(&self) -> u32 {
        self.sectors_per_cluster * SECTOR as u32
    }

    /// First sector of a cluster.
    pub fn cluster_sector(&self, cluster: u32) -> u32 {
        self.reserved + self.fats * self.fat_size + (cluster - 2) * self.sectors_per_cluster
    }

    fn is_cluster(&self, c: u32) -> bool {
        (2..self.cluster_count + 2).contains(&c)
    }

    /// The clusters of the chain starting at `first`, at most `max` of them (more is [`Error::BadChain`]).
    pub fn chain<D: Disk>(&self, disk: &mut D, first: u32, max: usize) -> Result<Vec<u32>, Error<D::Error>> {
        let mut fat = FatCache::new(*self);
        let mut out = Vec::new();
        let mut c = first;
        loop {
            if !self.is_cluster(c) || out.len() == max {
                return Err(Error::BadChain);
            }
            out.push(c);
            let next = fat.get(disk, c)?;
            if next >= 0x0FFF_FFF8 {
                return Ok(out);
            }
            c = next;
        }
    }
}

/// One FAT sector at a time (the first copy).
struct FatCache {
    v: Volume,
    sector: Option<u32>,
    buf: [u8; SECTOR],
}

impl FatCache {
    fn new(v: Volume) -> Self {
        FatCache { v, sector: None, buf: [0; SECTOR] }
    }

    fn get<D: Disk>(&mut self, disk: &mut D, cluster: u32) -> Result<u32, Error<D::Error>> {
        let sector = self.v.reserved + cluster / PER_SECTOR;
        if self.sector != Some(sector) {
            disk.read(sector, &mut self.buf)?;
            self.sector = Some(sector);
        }
        let i = (cluster % PER_SECTOR) as usize * 4;
        Ok(u32::from_le_bytes(self.buf[i..i + 4].try_into().unwrap()) & FAT_MASK)
    }
}

/// Where a root directory entry lives.
struct Slot {
    sector: u32,
    offset: usize,
}

/// Walks the root directory; `f` gets each 32-byte entry until it returns `Some`.
fn walk_root<D: Disk, T>(
    disk: &mut D,
    v: &Volume,
    mut f: impl FnMut(&[u8], Slot) -> Option<T>,
) -> Result<Option<T>, Error<D::Error>> {
    // a root directory of more than 64 clusters is not one we know
    let clusters = v.chain(disk, v.root_cluster, 64)?;
    let mut buf = [0u8; SECTOR];
    for c in clusters {
        let first = v.cluster_sector(c);
        for sector in first..first + v.sectors_per_cluster {
            disk.read(sector, &mut buf)?;
            for offset in (0..SECTOR).step_by(32) {
                if let Some(t) = f(&buf[offset..offset + 32], Slot { sector, offset }) {
                    return Ok(Some(t));
                }
            }
        }
    }
    Ok(None)
}

/// The file named `name` (8.3, space padded, upper case: `b"OPENCC60LFS"`) in the root directory.
pub fn find<D: Disk>(disk: &mut D, v: &Volume, name: &[u8; 11]) -> Result<Option<Entry>, Error<D::Error>> {
    let mut end = false;
    walk_root(disk, v, |e, _| {
        if end || e[0] == 0 {
            end = true; // no entry after the first free one with a zero name
            return None;
        }
        // not deleted, not a long name piece (attribute 0x0F), not a directory or a volume label
        let file = e[0] != 0xE5 && e[11] & 0x0F != 0x0F && e[11] & 0x18 == 0;
        (file && &e[..11] == name).then(|| Entry {
            first_cluster: u32::from(u16::from_le_bytes([e[20], e[21]])) << 16
                | u32::from(u16::from_le_bytes([e[26], e[27]])),
            size: u32::from_le_bytes(e[28..32].try_into().unwrap()),
        })
    })
}

/// Creates `name` in the root directory with `clusters` contiguous clusters (content left as it was on the disk).
/// The caller has checked that it does not exist yet. `date`: FAT date of the entry (`(year - 1980) << 9 | month << 5 |
/// day`).
pub fn create<D: Disk>(
    disk: &mut D,
    v: &Volume,
    name: &[u8; 11],
    clusters: u32,
    date: u16,
) -> Result<Entry, Error<D::Error>> {
    let size = clusters.checked_mul(v.cluster_bytes()).ok_or(Error::NoSpace)?;
    // the directory slot first (nothing written yet if there is none)
    let slot = walk_root(disk, v, |e, slot| (e[0] == 0 || e[0] == 0xE5).then_some(slot))?.ok_or(Error::RootFull)?;
    let first = free_run(disk, v, clusters)?;
    write_chain(disk, v, first, clusters)?;
    update_fs_info(disk, v, clusters, first + clusters)?;
    let mut buf = [0u8; SECTOR];
    disk.read(slot.sector, &mut buf)?;
    let e = &mut buf[slot.offset..slot.offset + 32];
    e.fill(0);
    e[..11].copy_from_slice(name);
    e[11] = 0x20; // archive
    for at in [16, 18, 24] {
        e[at..at + 2].copy_from_slice(&date.to_le_bytes()); // created, accessed, modified
    }
    e[20..22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
    e[26..28].copy_from_slice(&(first as u16).to_le_bytes());
    e[28..32].copy_from_slice(&size.to_le_bytes());
    disk.write(slot.sector, &buf)?;
    Ok(Entry { first_cluster: first, size })
}

/// The first run of `n` free clusters (lowest numbers first).
fn free_run<D: Disk>(disk: &mut D, v: &Volume, n: u32) -> Result<u32, Error<D::Error>> {
    let mut fat = FatCache::new(*v);
    let (mut start, mut len) = (2, 0);
    for c in 2..v.cluster_count + 2 {
        if fat.get(disk, c)? == 0 {
            if len == 0 {
                start = c;
            }
            len += 1;
            if len == n {
                return Ok(start);
            }
        } else {
            len = 0;
        }
    }
    Err(Error::NoSpace)
}

/// Links `first..first + n` into one chain, in every FAT copy (the 4 top bits of each entry are kept). The whole
/// first copy before the second: a cut leaves the second copy as it was where they differ ([`mismatches`]).
fn write_chain<D: Disk>(disk: &mut D, v: &Volume, first: u32, n: u32) -> Result<(), Error<D::Error>> {
    let last = first + n - 1;
    let mut buf = vec![0u8; SECTOR];
    for copy in 0..v.fats {
        for fat_sector in first / PER_SECTOR..=last / PER_SECTOR {
            let sector = v.reserved + copy * v.fat_size + fat_sector;
            disk.read(sector, &mut buf)?;
            for i in 0..PER_SECTOR {
                let c = fat_sector * PER_SECTOR + i;
                if (first..=last).contains(&c) {
                    let at = i as usize * 4;
                    let old = u32::from_le_bytes(buf[at..at + 4].try_into().unwrap());
                    let next = if c == last { END_OF_CHAIN } else { c + 1 };
                    buf[at..at + 4].copy_from_slice(&((old & !FAT_MASK) | next).to_le_bytes());
                }
            }
            disk.write(sector, &buf)?;
        }
    }
    Ok(())
}

/// Takes `used` clusters off the free count and moves the next free hint, when the FSInfo sector is valid.
fn update_fs_info<D: Disk>(disk: &mut D, v: &Volume, used: u32, next: u32) -> Result<(), Error<D::Error>> {
    if v.fs_info == 0 || v.fs_info == 0xFFFF || v.fs_info >= v.reserved {
        return Ok(());
    }
    let mut buf = [0u8; SECTOR];
    disk.read(v.fs_info, &mut buf)?;
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    if u32_at(&buf, 0) != 0x4161_5252 || u32_at(&buf, 484) != 0x6141_7272 || u32_at(&buf, 508) != 0xAA55_0000 {
        return Ok(());
    }
    let free = u32_at(&buf, 488);
    if free != 0xFFFF_FFFF {
        buf[488..492].copy_from_slice(&free.saturating_sub(used).to_le_bytes());
    }
    let hint = if next < v.cluster_count + 2 { next } else { 0xFFFF_FFFF };
    buf[492..496].copy_from_slice(&hint.to_le_bytes());
    disk.write(v.fs_info, &buf)?;
    Ok(())
}

/// A FAT sector whose first copy differs from the second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mismatch {
    /// Sector index within a FAT.
    pub sector: u32,
    /// Entries that differ.
    pub entries: u32,
    /// Every differing entry is free in the second copy: the first copy got clusters the second did not, as when
    /// [`create`] is cut between the two copies. Putting the second copy back frees them.
    pub extra_in_first: bool,
}

/// The FAT sectors whose first two copies differ (at most `max`); none on a volume with one FAT.
pub fn mismatches<D: Disk>(disk: &mut D, v: &Volume, max: usize) -> Result<Vec<Mismatch>, Error<D::Error>> {
    const CHUNK: u32 = 16;
    let mut out = Vec::new();
    if v.fats < 2 {
        return Ok(out);
    }
    let (mut a, mut b) = (vec![0u8; CHUNK as usize * SECTOR], vec![0u8; CHUNK as usize * SECTOR]);
    let mut at = 0;
    while at < v.fat_size && out.len() < max {
        let n = CHUNK.min(v.fat_size - at);
        let len = n as usize * SECTOR;
        disk.read(v.reserved + at, &mut a[..len])?;
        disk.read(v.reserved + v.fat_size + at, &mut b[..len])?;
        for i in 0..n as usize {
            let (sa, sb) = (&a[i * SECTOR..(i + 1) * SECTOR], &b[i * SECTOR..(i + 1) * SECTOR]);
            if sa == sb {
                continue;
            }
            let (mut entries, mut extra_in_first) = (0, true);
            for (ea, eb) in sa.chunks(4).zip(sb.chunks(4)) {
                if ea != eb {
                    entries += 1;
                    extra_in_first &= u32::from_le_bytes(eb.try_into().unwrap()) & FAT_MASK == 0;
                }
            }
            out.push(Mismatch { sector: at + i as u32, entries, extra_in_first });
            if out.len() == max {
                break;
            }
        }
        at += n;
    }
    Ok(out)
}

/// Writes the second FAT copy's sectors over the first's (sector indexes within a FAT, from [`mismatches`]).
pub fn restore_first_copy<D: Disk>(disk: &mut D, v: &Volume, sectors: &[u32]) -> Result<(), Error<D::Error>> {
    let mut buf = [0u8; SECTOR];
    for &s in sectors {
        if v.fats < 2 || s >= v.fat_size {
            return Err(Error::BadChain);
        }
        disk.read(v.reserved + v.fat_size + s, &mut buf)?;
        disk.write(v.reserved + s, &buf)?;
    }
    Ok(())
}
