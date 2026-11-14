//! The sensors' batteries written in the ride (FIT `device_info`), read back with `fitparser`, after a normal end
//! and after a recovery.
use fit::{DeviceInfo, Record, Source};
use fitparser::profile::MesgNum;
use recorder::{Recorder, Recovered, recover};
use ride_store::{
    littlefs2::fs::{Allocation, Filesystem},
    ram::RamFlash,
};

type Flash = RamFlash<32>;
const ID: u32 = 1_792_399_227;
const T0: u32 = 1000;

fn hr(timestamp: u32, status: u8, level: u8) -> DeviceInfo {
    DeviceInfo {
        timestamp,
        device_index: 1,
        source: Source::AntPlus { device_type: 120, number: 12345, transmission: 1 },
        battery_status: status,
        battery_level: Some(level),
    }
}

fn ride(fs: &Filesystem<'_, Flash>) -> Recorder {
    let mut r = Recorder::start(fs, ID, T0, 42).unwrap();
    for i in 0..30 {
        r.record(fs, &Record { timestamp: T0 + i, speed_mm_s: Some(8_000), ..Default::default() }).unwrap();
        if i == 2 {
            r.device(fs, &hr(T0 + i, 3, 40)).unwrap();
        }
        if i == 20 {
            r.device(fs, &hr(T0 + i, 4, 12)).unwrap();
        }
    }
    r
}

/// The batteries of finished ride [`ID`]: (status, level).
fn batteries(fs: &Filesystem<'_, Flash>) -> Vec<(String, String)> {
    let mut size = 0;
    ride_store::finished(fs, |_, n| size = n).unwrap();
    let mut file = vec![0; size];
    ride_store::read(fs, ID, true, &mut file).unwrap();
    let messages = fitparser::from_bytes(&file).unwrap();
    messages
        .iter()
        .filter(|m| m.kind() == MesgNum::DeviceInfo)
        .map(|m| {
            let f = |name: &str| format!("{}", m.fields().iter().find(|f| f.name() == name).unwrap().value());
            (f("battery_status"), f("battery_level"))
        })
        .collect()
}

#[test]
fn the_batteries_are_in_the_ride() {
    let mut flash = Flash::new();
    Filesystem::format(&mut flash).unwrap();
    let mut alloc = Allocation::new();
    let fs = Filesystem::mount(&mut alloc, &mut flash).unwrap();
    let r = ride(&fs);
    let totals = r.stop(&fs, T0 + 30, 0).unwrap();
    assert_eq!(totals.timer_ms, 30_000, "the summary as without them");
    let want = vec![("ok".to_string(), "40".to_string()), ("low".to_string(), "12".to_string())];
    assert_eq!(batteries(&fs), want);
}

#[test]
fn the_batteries_are_kept_by_a_recovery() {
    let mut flash = Flash::new();
    Filesystem::format(&mut flash).unwrap();
    let mut alloc = Allocation::new();
    let fs = Filesystem::mount(&mut alloc, &mut flash).unwrap();
    let mut r = ride(&fs);
    r.flush(&fs).unwrap();
    let _ = r; // the power cut: never stopped
    let mut closed = false;
    recover(&fs, 0, None, |e| closed |= matches!(e, Recovered::Closed { .. })).unwrap();
    assert!(closed);
    assert_eq!(batteries(&fs).len(), 2);
}
