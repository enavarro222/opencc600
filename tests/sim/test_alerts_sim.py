"""The alerts' beeps on the emulated device: off the route, and rolling without a ride started. The firmware logs each
sound it sends to the nRF (`sound 0x..`), muted ones not."""
import pytest

import sim

if why := sim.missing():
    pytest.skip(why, allow_module_level=True)

ON_ROUTE = "434500000 20500000"
OFF_ROUTE = "434500000 21000000"
KEY_BEEP, OFF_ROUTE_BEEP, START_REMINDER_BEEP = "sound 0x00", "sound 0x0e", "sound 0x02"


def count(run: sim.Run, pattern: str) -> int:
    return len(run.lines(pattern))


def ride_off_the_route(tmp_path, name: str, *settings: str) -> sim.Run:
    """A ride started on the route, then ~4 km off it, with these settings."""
    out = tmp_path / name
    out.mkdir()
    script = sim.Script(start=3.0)
    script.at("ble connect")
    script.at("ble mtu 247")
    script.at("ble discover", then=0.3)
    script.at(f"ble subscribe {sim.TX_CCCD}", then=0.3)
    script.write(sim.HELLO, then=0.5)
    script.send_file(sim.ROUTE, sim.climbs_route(out))
    for s in settings:
        script.at(f"serial set {s}")
    script.at(f"serial fix {ON_ROUTE} 3000 0", then=1.0)
    script.at("serial key 2 click", then=2.0)  # start
    script.at(f"serial fix {OFF_ROUTE} 3000 0", then=3.0)
    run = sim.run(script, out, sim.flash_image(out), max_seconds=script.t + 2)
    assert not run.lines(r"PANIC|panicked"), f"the firmware panicked: see {out / 'run.log'}"
    assert run.lines(r"ride \d+: started"), f"the ride did not start: see {out / 'run.log'}"
    return run


def test_off_the_route_beeps_apart_from_the_keys(tmp_path):
    # the keys' beeps off: the off-route beep still sounds
    run = ride_off_the_route(tmp_path, "keys-off", "sound off")
    assert count(run, r"alert: off the route") == 1
    assert count(run, OFF_ROUTE_BEEP) == 1
    assert count(run, KEY_BEEP) == 0
    # the off-route beep off: the banner's alert, no beep; the keys still beep
    run = ride_off_the_route(tmp_path, "off-route-off", "off_route_beep off")
    assert count(run, r"alert: off the route") == 1
    assert count(run, OFF_ROUTE_BEEP) == 0
    assert count(run, KEY_BEEP) == 1


def test_rolling_on_the_home_screen_reminds_to_start(tmp_path):
    def roll(seconds: int):
        # a position a second, as tools/replay_gpx.py: a simulated fix lasts 3 s
        for _ in range(seconds):
            script.at(f"serial fix {ON_ROUTE} 3000 0", then=1.0)

    script = sim.Script(start=3.0)
    script.at("serial set start_reminder off")
    roll(25)  # the reminder off
    script.at("serial set start_reminder on")
    roll(25)
    script.at("serial screen ?")
    run = sim.run(script, tmp_path, sim.flash_image(tmp_path), max_seconds=script.t + 5)
    assert not run.lines(r"PANIC|panicked"), "the firmware panicked: see run.log"
    lines = run.log.splitlines()
    on = next(i for i, l in enumerate(lines) if "usb: set start_reminder=on" in l)
    reminders = [i for i, l in enumerate(lines) if "alert: rolling without a ride" in l]
    assert len(reminders) == 1 and reminders[0] > on, "one reminder, once the setting is on: see run.log"
    assert count(run, START_REMINDER_BEEP) == 1
    assert run.lines(r"screen Home"), "never starts a ride on its own"
