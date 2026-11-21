"""The same image on an emulated CC700 Pro (sim.py, docs/CC700PRO.md): the board told from its eFuses, our littlefs in
a file of its FAT32 eMMC, its touch panel clicking the keys whose labels are tapped.

    uv run --project tests/hil pytest tests/sim
"""
import subprocess

import pytest

import sim

if why := sim.pro_missing():
    pytest.skip(why, allow_module_level=True)


def screens(run: sim.Run) -> list[str]:
    """What `screen ?` answered, in order."""
    return [m[1] for m in run.lines(r"screen (\w+)")]


def tap(script: sim.Script, x: int, y: int, then: float = 1.0) -> None:
    """A finger down for 100 ms at (x, y), screen pixels."""
    script.at(f"touch {x} {y} 1", then=0.1)
    script.at(f"touch {x} {y} 0", then=then)


def boot(tmp_path, script: sim.Script, emmc) -> sim.Run:
    run = sim.run(script, tmp_path, sim.flash_image(tmp_path, "cc700pro"), max_seconds=script.t + 10, emmc=emmc)
    assert not run.lines(r"PANIC|panicked"), "the firmware panicked: see run.log"
    assert not run.lines(r"emmc: no storage file|FAT copy put back"), "the eMMC file failed: see run.log"
    assert run.lines(r"opencc600: booted \(CC700 Pro board\)"), "not taken for a CC700 Pro: see run.log"
    return run


def test_storage_is_a_file_on_the_emmc_kept_from_one_boot_to_the_next(tmp_path):
    emmc = sim.emmc_image(tmp_path)
    script = sim.Script(start=0.0)
    script.at("serial screen ?", then=5.0)
    first = boot(tmp_path, script, emmc)
    assert first.lines(r"emmc: OPENCC60\.LFS made")
    assert first.lines(r"storage: blank partition, formatted")
    assert first.lines(r"storage: 0 rides, \d+ / 1950 blocks free")

    second = boot(tmp_path, script, emmc)
    assert not second.lines(r"OPENCC60\.LFS made"), "the file must be found again, not made anew"
    assert not second.lines(r"formatted"), "the existing storage must not be reformatted"
    assert second.lines(r"emmc: storage file ready")
    # the volume as the vendor firmware and a computer would see it (in vendor USB mode)
    fsck = subprocess.run(["fsck.fat", "-n", str(emmc)], capture_output=True, text=True)
    assert fsck.returncode == 0, fsck.stdout + fsck.stderr


def test_a_tap_on_a_key_label_clicks_that_key(tmp_path):
    script = sim.Script(start=5.0)     # booted by then
    script.at("serial screen ?", then=0.5)
    tap(script, 20, 300)            # "Menu", bottom left
    script.at("serial screen ?", then=0.5)
    tap(script, 120, 160)           # the content: no key
    script.at("serial screen ?", then=0.5)
    tap(script, 20, 12)             # "Retour", top left
    script.at("serial screen ?", then=0.5)
    run = boot(tmp_path, script, sim.emmc_image(tmp_path))

    assert run.lines(r"touch: Cst328")
    assert run.lines(r"touch: Tap \{ x: 20, y: 300 \} -> Some\(BottomLeft\)")
    assert run.lines(r"touch: Tap \{ x: 120, y: 160 \} -> None")
    assert run.lines(r"touch: Tap \{ x: 20, y: 12 \} -> Some\(TopLeft\)")
    assert screens(run) == ["Home", "Menu", "Menu", "Home"]


# What esp-radio's BLE controller takes of the internal RAM at its init (measured on the CC700 Pro, 2026-11-19: 35 984
# bytes free before it, 260 after). Short of it, an assertion in the ROM's r_lld_core_init panics the firmware, at
# every boot. The emulator's virtual controller takes much less: the test checks what the firmware has left for it.
BLE_CONTROLLER_BYTES = 35_724


def internal_free_for_ble(run: sim.Run) -> int:
    found = run.lines(r"ble: (\d+) bytes of internal RAM free for the controller")
    assert found, "no internal RAM figure before the BLE controller: see run.log"
    return int(found[-1][1])


def test_a_paused_ride_reopened_at_power_on_leaves_the_ble_controller_its_ram(tmp_path):
    """Seen on 2026-11-19: a ride paused, the CC700 Pro switched off, and every boot panicked on the splash screen
    (the controller's init failed): reopening the ride took 1 112 bytes of internal RAM more, before the controller,
    whose margin was 260 bytes."""
    emmc = sim.emmc_image(tmp_path)
    script = sim.Script(start=0.0)
    script.at("board usb off")
    script.at("board battery 80 3900", then=5.0)
    script.at("serial set auto_pause off")
    script.at("serial fix 450000000 50000000 0 0", then=0.5)  # the time, to start a ride
    script.at("serial key 2 click", then=2.0)  # start
    script.at("serial key 2 click", then=1.0)  # pause
    first = boot(tmp_path, script, emmc)
    assert internal_free_for_ble(first) >= BLE_CONTROLLER_BYTES

    again = sim.Script(start=0.0)
    again.at("board usb off", then=5.0)
    second = boot(tmp_path, again, emmc)
    assert second.lines(r"reopened paused"), "the paused ride was not found again: see run.log"
    free = internal_free_for_ble(second)
    assert free >= BLE_CONTROLLER_BYTES, f"{free} bytes of internal RAM left for the BLE controller, it takes more"
