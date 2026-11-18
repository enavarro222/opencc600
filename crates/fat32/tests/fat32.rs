//! Against real FAT32 images made by `mkfs.fat` and filled with mtools, as the vendor's eMMC is (FAT32, 4 KiB
//! clusters, no partition table): after `create`, `fsck.fat -n` must find the volume clean, mtools must list the
//! file, and the files already there must read back unchanged.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::Command;

use fat32::{Disk, Error, SECTOR, Volume, create, find, mismatches, restore_first_copy};

const NAME: &[u8; 11] = b"OPENCC60LFS";
/// 2026-11-18
const DATE: u16 = (46 << 9) | (11 << 5) | 18;

struct FileDisk(File);

impl Disk for FileDisk {
    type Error = std::io::Error;
    fn read(&mut self, sector: u32, buf: &mut [u8]) -> std::io::Result<()> {
        assert_eq!(buf.len() % SECTOR, 0);
        self.0.seek(SeekFrom::Start(u64::from(sector) * SECTOR as u64))?;
        self.0.read_exact(buf)
    }
    fn write(&mut self, sector: u32, buf: &[u8]) -> std::io::Result<()> {
        assert_eq!(buf.len() % SECTOR, 0);
        self.0.seek(SeekFrom::Start(u64::from(sector) * SECTOR as u64))?;
        self.0.write_all(buf)
    }
}

fn run(cmd: &str, args: &[&str]) -> std::process::Output {
    let out = Command::new(cmd).args(args).env("MTOOLS_SKIP_CHECK", "1").output().unwrap();
    assert!(
        out.status.success(),
        "{cmd} {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

/// A FAT32 image of `mb` MB, 4 KiB clusters, with the vendor's kind of tree.
fn image(dir: &Path, mb: u32, fat: &str) -> std::path::PathBuf {
    let img = dir.join("emmc.img");
    run(
        "/usr/sbin/mkfs.fat",
        &["-F", fat, "-s", "8", "-S", "512", "-R", "1812", "-C", img.to_str().unwrap(), &(mb * 1024).to_string()],
    );
    img
}

fn mtools(img: &Path, cmd: &str, args: &[&str]) -> String {
    let mut all = vec!["-i", img.to_str().unwrap()];
    all.extend_from_slice(args);
    String::from_utf8(run(cmd, &all).stdout).unwrap()
}

fn fill(img: &Path, dir: &Path) -> Vec<(String, Vec<u8>)> {
    for d in ["::FITS", "::MAP", "::CONFIG", "::AUDIO", "::FITS/FIT"] {
        mtools(img, "mmd", &[d]);
    }
    let mut files = Vec::new();
    for (i, (name, len)) in
        [("MAP/BG.ETU", 300_000), ("CONFIG/ProductInfo.config", 368), ("FITS/FIT/RIDE1.FIT", 90_000), ("hello.txt", 11)]
            .into_iter()
            .enumerate()
    {
        let data: Vec<u8> = (0..len).map(|j| (j * 7 + i * 13) as u8).collect();
        let src = dir.join(format!("src{i}"));
        std::fs::write(&src, &data).unwrap();
        mtools(img, "mcopy", &[src.to_str().unwrap(), &format!("::{name}")]);
        files.push((name.to_string(), data));
    }
    files
}

fn check_untouched(img: &Path, dir: &Path, files: &[(String, Vec<u8>)]) {
    for (i, (name, data)) in files.iter().enumerate() {
        let back = dir.join(format!("back{i}"));
        mtools(img, "mcopy", &["-n", &format!("::{name}"), back.to_str().unwrap()]);
        assert_eq!(&std::fs::read(&back).unwrap(), data, "{name} changed");
    }
}

fn fsck_clean(img: &Path) {
    let out = Command::new("/usr/sbin/fsck.fat").args(["-n", "-v", img.to_str().unwrap()]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "fsck.fat: {text}{}", String::from_utf8_lossy(&out.stderr));
    // fsck.fat -n exits 0 even when it would fix something with -a: it says so
    for bad in ["Free cluster summary", "lost", "Reclaim", "Truncating", "differ", "Dirty bit", "Orphaned"] {
        assert!(!text.contains(bad), "fsck.fat found `{bad}`:\n{text}");
    }
}

#[test]
fn creates_a_file_fsck_accepts_and_finds_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let img = image(dir.path(), 300, "32");
    let files = fill(&img, dir.path());
    let mut disk = FileDisk(File::options().read(true).write(true).open(&img).unwrap());
    let v = Volume::open(&mut disk).unwrap();
    assert_eq!(v.cluster_bytes(), 4096);
    assert_eq!(find(&mut disk, &v, NAME).unwrap(), None);

    let created = create(&mut disk, &v, NAME, 1950, DATE).unwrap();
    assert_eq!(created.size, 1950 * 4096);
    assert_eq!(find(&mut disk, &v, NAME).unwrap(), Some(created));
    let chain = v.chain(&mut disk, created.first_cluster, 1950).unwrap();
    assert_eq!(chain.len(), 1950);
    assert!(chain.windows(2).all(|w| w[1] == w[0] + 1), "contiguous");
    drop(disk);

    fsck_clean(&img);
    let listing = mtools(&img, "mdir", &["::"]);
    assert!(listing.contains("OPENCC60 LFS") && listing.contains("7987200"), "{listing}");
    check_untouched(&img, dir.path(), &files);
}

#[test]
fn skips_used_clusters_after_deletions() {
    let dir = tempfile::tempdir().unwrap();
    let img = image(dir.path(), 300, "32");
    let files = fill(&img, dir.path());
    // holes too small for the file between used clusters
    for i in 0..20 {
        let src = dir.path().join(format!("hole{i}"));
        std::fs::write(&src, vec![i as u8; 40_000]).unwrap();
        mtools(&img, "mcopy", &[src.to_str().unwrap(), &format!("::HOLE{i}.BIN")]);
    }
    for i in (0..20).step_by(2) {
        mtools(&img, "mdel", &[&format!("::HOLE{i}.BIN")]);
    }
    let mut disk = FileDisk(File::options().read(true).write(true).open(&img).unwrap());
    let v = Volume::open(&mut disk).unwrap();
    let created = create(&mut disk, &v, NAME, 1950, DATE).unwrap();
    let chain = v.chain(&mut disk, created.first_cluster, 1950).unwrap();
    assert_eq!(chain.len(), 1950);
    drop(disk);
    fsck_clean(&img);
    check_untouched(&img, dir.path(), &files);
    for i in (1..20).step_by(2) {
        let back = dir.path().join(format!("hb{i}"));
        mtools(&img, "mcopy", &["-n", &format!("::HOLE{i}.BIN"), back.to_str().unwrap()]);
        assert_eq!(std::fs::read(&back).unwrap(), vec![i as u8; 40_000]);
    }
}

#[test]
fn refuses_what_is_not_fat32() {
    let dir = tempfile::tempdir().unwrap();
    let img = image(dir.path(), 64, "16");
    let mut disk = FileDisk(File::options().read(true).write(true).open(&img).unwrap());
    assert!(matches!(Volume::open(&mut disk), Err(Error::NotFat32)));
    let blank = dir.path().join("blank.img");
    std::fs::write(&blank, vec![0u8; 1 << 20]).unwrap();
    let mut disk = FileDisk(File::open(&blank).unwrap());
    assert!(matches!(Volume::open(&mut disk), Err(Error::NotFat32)));
}

#[test]
fn no_room_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let img = image(dir.path(), 300, "32");
    let before = std::fs::read(&img).unwrap();
    let mut disk = FileDisk(File::options().read(true).write(true).open(&img).unwrap());
    let v = Volume::open(&mut disk).unwrap();
    assert!(matches!(create(&mut disk, &v, NAME, v.cluster_count + 1, DATE), Err(Error::NoSpace)));
    drop(disk);
    assert!(std::fs::read(&img).unwrap() == before, "image changed");
}

/// Fails every write after the first `left`, as a cut would stop them.
struct CutDisk {
    disk: FileDisk,
    left: usize,
}

impl Disk for CutDisk {
    type Error = std::io::Error;
    fn read(&mut self, sector: u32, buf: &mut [u8]) -> std::io::Result<()> {
        self.disk.read(sector, buf)
    }
    fn write(&mut self, sector: u32, buf: &[u8]) -> std::io::Result<()> {
        if self.left == 0 {
            return Err(std::io::Error::other("cut"));
        }
        self.left -= 1;
        self.disk.write(sector, buf)
    }
}

#[test]
fn a_create_cut_in_the_first_fat_is_undone_from_the_second() {
    let dir = tempfile::tempdir().unwrap();
    let img = image(dir.path(), 300, "32");
    fill(&img, dir.path());
    let before = std::fs::read(&img).unwrap();
    let file = || FileDisk(File::options().read(true).write(true).open(&img).unwrap());
    let v = Volume::open(&mut file()).unwrap();
    assert_eq!(mismatches(&mut file(), &v, 100).unwrap(), vec![]);
    // 1950 clusters span 16 or 17 FAT sectors; the whole first copy is written before the second. A cut there is
    // undone; one while the second copy is written leaves lost clusters behind (fsck.fat frees them).
    for cut in [1, 5, 15] {
        let mut disk = CutDisk { disk: file(), left: cut };
        assert!(matches!(create(&mut disk, &v, NAME, 1950, DATE), Err(Error::Disk(_))));
        let found = mismatches(&mut file(), &v, 100).unwrap();
        assert_eq!(found.len(), cut, "{found:?}");
        assert!(found.iter().all(|m| m.extra_in_first && m.entries > 0));
        let sectors: Vec<u32> = found.iter().map(|m| m.sector).collect();
        restore_first_copy(&mut file(), &v, &sectors).unwrap();
        assert!(std::fs::read(&img).unwrap() == before, "cut after {cut} writes: not back to the original");
    }
    // and the file can be made afterwards
    create(&mut file(), &v, NAME, 1950, DATE).unwrap();
    fsck_clean(&img);
}

#[test]
fn copies_that_differ_otherwise_are_not_extra_clusters() {
    let dir = tempfile::tempdir().unwrap();
    let img = image(dir.path(), 300, "32");
    fill(&img, dir.path());
    let mut disk = FileDisk(File::options().read(true).write(true).open(&img).unwrap());
    let v = Volume::open(&mut disk).unwrap();
    // a used entry of the second copy cleared in the first (cluster 2, the root directory): not ours to free
    let mut s = [0u8; SECTOR];
    disk.read(0, &mut s).unwrap();
    let fat = u32::from(u16::from_le_bytes([s[14], s[15]]));
    disk.read(fat, &mut s).unwrap();
    assert_ne!(&s[8..12], &[0; 4]);
    s[8..12].fill(0);
    disk.write(fat, &s).unwrap();
    let found = mismatches(&mut disk, &v, 100).unwrap();
    assert_eq!(found, vec![fat32::Mismatch { sector: 0, entries: 1, extra_in_first: false }]);
}
