"""A paired ANT+ heart rate strap whose battery is low, on the emulated device: told on the screen, and written in
the ride (FIT `device_info`) when it is recorded."""
import pytest

import sim

if why := sim.missing():
    pytest.skip(why, allow_module_level=True)

HR = "120 12345 1"


def hr_page(page: int, toggle: bool, rest: str = "000000", bpm: int = 140) -> str:
    """A heart rate page, hex: its number (bit 7 the toggle), 3 bytes, the beat time and count, the rate."""
    return f"{page | (0x80 if toggle else 0):02X}{rest}0000{1:02X}{bpm:02X}"


def test_a_low_strap_battery_is_told_and_recorded(tmp_path):
    script = sim.Script(start=5.0)
    script.at("serial set auto_off_min 0")
    script.at("serial set auto_pause off")
    script.at(f"serial set hr ant:{HR.replace(' ', ':')}", then=7.0)  # the channel opens 10 s after the boot
    # a strap that pages: the toggle flips every 4 pages; its battery page (7) now and then, 12 %, low
    for i in range(24):
        page = hr_page(7, (i // 4) % 2 == 1, "0C0043") if i % 8 == 7 else hr_page(4, (i // 4) % 2 == 1)
        script.at(f"board ant {HR} {page}", then=0.25)
    # a ride: the battery written in it
    script.at("serial fix 450000000 50000000 3000 0", then=0.5)
    script.at("serial key 2 click", then=0.5)
    for i in range(6):
        script.at("serial fix 450000000 50000000 3000 0", then=0.5)
        script.at(f"board ant {HR} {hr_page(7, i % 2 == 1, '0C0043')}", then=0.5)
    run = sim.run(script, tmp_path, sim.flash_image(tmp_path), max_seconds=script.t + 5)

    assert not run.lines(r"PANIC|panicked"), "the firmware panicked: see run.log"
    assert run.lines(r"sensor battery low: Cardio : 12 %"), "not told: see run.log"
    assert run.lines(r"ride: sensor 0 battery Battery \{ percent: Some\(12\), status: Low \}"), "not recorded: see run.log"
