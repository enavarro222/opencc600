"""Automatic power off on the emulated device, its time running faster than real time: the ride saved and the device
left on its end screen, on battery, it is announced then switched off after `auto_off_min`, as during a ride."""
import pytest

import sim

if why := sim.missing():
    pytest.skip(why, allow_module_level=True)


def screens(run: sim.Run) -> list[str]:
    """What `screen ?` answered, in order."""
    return [m[1] for m in run.lines(r"screen (\w+)")]


def test_switched_off_when_left_on_the_end_screen(tmp_path):
    script = sim.Script(start=0.0)
    script.at("board usb off")
    script.at("board battery 80 3900", then=5.0)
    script.at("serial set auto_off_min 1")
    script.at("serial set auto_pause off")  # else still, the ride is auto-paused and its main key lifts that pause
    script.at("serial fix 450000000 50000000 0 0", then=0.5)  # the time, to start a ride
    script.at("serial key 2 click", then=2.0)  # start
    script.at("serial key 2 click", then=0.5)  # pause
    script.at("serial key 1 click", then=0.5)  # finish: an empty ride asks...
    script.at("serial key 1 click", then=1.0)  # ...saved with the bottom left key
    script.at("serial screen ?", then=75.0)
    # switched off on battery: no answer any more
    script.at("serial screen ?", then=2.0)
    run = sim.run(script, tmp_path, sim.flash_image(tmp_path), max_seconds=script.t + 5)

    assert not run.lines(r"PANIC|panicked"), "the firmware panicked: see run.log"
    assert run.lines(r"auto off: announced"), "the power off was not announced: see run.log"
    assert run.lines(r"auto off: still for 1 min")
    assert len(run.lines(r"INFO - power off(\x1b\[0m)?$")) == 1
    assert screens(run) == ["Saved"]
