# opencc600 features

The screens below are the firmware's own drawing code, rendered on a PC by `cargo test -p ui --test screens`
(synthetic rides and routes; the UI is in French for now). The earlier clickable mock-up remains in
[`prototype/`](prototype/) as an unpublished archive.

One image for the GEOID CC600, CC700 and CC700 Pro ([CC700.md](CC700.md), [CC700PRO.md](CC700PRO.md)); on the
CC700 Pro's touch screen, a tap on a key's label clicks that key.

## Ride pages picked for the ride

No page editor: the device picks the pages from what it sees at the start (route loaded, power meter paired,
"explore" or "train"). Large anti-aliased figures (Barlow Condensed), a layout that never moves during a ride,
distances under 1 km in metres, auto-scroll, a night theme.

| Essential | Altitude | Effort (power meter) | Cardio (heart rate only) | Night |
|:-:|:-:|:-:|:-:|:-:|
| ![Essential page](screens/ride-page1.png) | ![Altitude page](screens/ride-page2.png) | ![Effort page](screens/effort-power.png) | ![Cardio page](screens/effort-cardio.png) | ![Night theme](screens/ride-page1-night.png) |

- **Barometric altitude and D+**: the barometer calibrated on the GNSS, D+ from the pressure only, spikes rejected
  ([ALTITUDE.md](ALTITUDE.md)).
- **Power and heart rate zones** set from the app; the pages are detailed in
  [PRODUCT.md](PRODUCT.md#ride-pages-chosen-for-the-rider-not-built-by-the-rider).

## Route, map and climbs

A GPX route sent from Musette over BLE (or over USB), the climbs found by the app when it builds the route.

| Map, around the rider | Whole route | Off route | Climbs | In a climb |
|:-:|:-:|:-:|:-:|:-:|
| ![Map page](screens/route-map-1km.png) | ![Whole route](screens/route-map-whole.png) | ![Off-route alert](screens/route-off.png) | ![Climbs list](screens/climbs-list.png) | ![In a climb](screens/climbs-in.png) |

- **Map page** turned to the heading, the part done in grey, remaining distance, scale bar from 50 m to 1 km, then
  the whole route (start and finish flags, visible on loops too).
- **Background map** around the route (roads, paths, water, forests, villages from OpenStreetMap), made and sent by
  Musette after the route, as detailed as the device has room for; a banner shows what is received.
- **Atlas** beneath it, kept when the route changes: countries, rivers and cities (Natural Earth) for Europe or
  France, more detail (main roads, lakes, towns) in the 13 regional packs, or an area picked on OSM in Musette;
  512 KiB at most, installed from Musette.
- **Off-route alert** beyond 50 m, with the distance to the route, and two beeps (Musette's "Bip hors de la
  trace", on its own, apart from the keys' beeps).
- **Climbs**: the last one done, the next ones with their distance; in a climb, distance, D+ and time left to the
  top, its profile coloured by gradient with the rider on it.
- **Free ride**: set the route aside from the menu, even mid-ride, without deleting it.

## Sensors

| Sensors | Search | Power meter calibration |
|:-:|:-:|:-:|
| ![Sensors menu](screens/sensors.png) | ![Sensor search](screens/sensor-scan.png) | ![Calibration](screens/calibrate-done.png) |

- **BLE** heart rate, speed / cadence and power, searched and paired from the device.
- **ANT+** through the nRF co-processor (written, tested on the PC; still to try with a real sensor).
- Power meter zero offset calibration. A sensor lost mid-ride keeps its place with "–" and a banner.
- **Sensor batteries**: the level (BLE, some ANT+ straps) or the state (ANT+) next to each connected sensor; a
  low one told by a banner once, and again at the start of each ride; written in the ride (FIT `device_info`).
- **BLE remotes** (cheap phone remotes, HID over GATT, including those that fake a touchscreen): paired from
  Sensors › Remote, then each button learned for a key by pressing it twice. They press the keys on every screen,
  and the bond is kept, so they reconnect at power-on. Tried with a Yiser-J6.

## Recording you can trust

| Home | Pause menu | Ride saved | Rides on the device |
|:-:|:-:|:-:|:-:|
| ![Home](screens/route-home.png) | ![Pause menu](screens/pause-menu.png) | ![Ride saved](screens/saved.png) | ![Rides](screens/rides.png) |

- **Auto-pause** below 1.5 km/h by default (0.1–10 km/h, or off, in Musette), resumed automatically above it;
  the wheel sensor's speed first, else the GPS. A manual pause always needs a manual resume. During an automatic
  pause, "Reprendre" restarts the timer until the rider moves, and the top key ends the ride.
- **Start reminder**: rolling at 9 km/h or more for 20 s on the home screen without a ride started, a "Tu
  roules ?" banner and a beep; told once, again after 2 min slower. The device never starts a ride on its own.
  Off in Musette ("Rappel de départ").
- **Moving time and total elapsed time** kept separately in the FIT file; average speed uses moving time.
- **FIT files that survive a power cut**: appended every 10 s, an interrupted ride closed and offered again at the
  next power-on; tested by cutting the power at every flash operation of a ride (PC) and by random resets on the
  device. Files checked with the Garmin FIT SDK.
- A ride paused at power-off, or the last finished one until the app has it (end screen, or "Sorties enregistrées"
  › "Actions…"), can be resumed; a ride started by mistake is erased.
- **Speed shown averaged over 3 s** so the GPS noise (±1 km/h) does not make it flicker; the FIT file keeps the raw
  speed, as the vendor firmware does.
- **Automatic power off** after 20 min without moving (set in Musette, 0 = never), during a ride or left on after
  it (not while the app is linked, charging or pairing a sensor), announced a minute before, a ride in progress
  kept to resume.
- Storage full handled: rides first, logs give way, a point every 5 s when nearly full.
- **GPS time written back to the RTC**, time zone as a POSIX rule with summer time.
- Charging screen, battery and storage status always in the top bar.

## Companion app (Musette, over BLE)

Settings, routes (with their climbs and background map) sent to the device, rides listed, downloaded and
acknowledged; the device tells the app its free room (`DeviceInfo`). The file
formats and the protocol are shared crates in the MIT [musette](https://github.com/enavarro222/musette)
repository.
