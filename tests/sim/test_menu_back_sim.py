"""The back key through the menus on the emulated device: the menu, the rides screen, the last ride's contextual menu,
then back all the way home (the menu once took its way back from the contextual menu: back to the rides screen,
another entry selected)."""
import pytest

import sim

if why := sim.missing():
    pytest.skip(why, allow_module_level=True)

BACK, NEXT, OK = 0, 1, 2


def test_back_from_the_rides_screen_reaches_home(tmp_path):
    script = sim.Script(start=5.0)
    script.at("serial set auto_off_min 0")
    script.at("serial set auto_pause off")
    # a ride, finished: the last one, resumable from the rides screen
    script.gnss(45.0, 5.0, kmh=10.8, then=0.5)
    script.press(OK, then=1.0)  # start
    script.wait(190)  # over 3 min: not an empty ride (EMPTY_RIDE_S)
    script.press(OK, then=0.5)  # pause
    script.press(NEXT, then=0.5)  # finish...
    script.press(OK, then=1.0)  # ...confirmed
    script.press(OK, then=0.5)  # end screen: home

    def key(k):
        script.press(k, then=0.5)
        script.at("serial screen ?", then=0.2)

    key(NEXT)  # menu: sensors
    key(NEXT)  # rides
    key(OK)  # the rides screen
    key(OK)  # the last ride's menu
    key(BACK)  # the rides screen
    key(BACK)  # the menu
    key(BACK)  # home
    run = sim.run(script, tmp_path, sim.flash_image(tmp_path), max_seconds=script.t + 5)

    assert not run.lines(r"PANIC|panicked"), "the firmware panicked: see run.log"
    assert [m[1] for m in run.lines(r"screen (\w+)")] == [
        "Menu", "Menu", "Rides", "RideMenu", "Rides", "Menu", "Home",
    ]
    # back in the menu, the entry it was left from still selected
    assert run.lines(r"screen Menu (\w+)")[-1][1] == "Rides"
