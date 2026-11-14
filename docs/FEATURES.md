# opencc600 features

The screens below are the firmware's own drawing code, rendered on a PC by `cargo test -p ui --test screens`
(synthetic rides and routes; the UI is in French for now). The earlier clickable mock-up remains in
[`prototype/`](prototype/) as an unpublished archive.

## Ride pages picked for the ride

No page editor: the device picks the pages from what it sees at the start (route loaded, power meter paired,
"explore" or "train"). Large anti-aliased figures (Barlow Condensed), a layout that never moves during a ride,
distances under 1 km in metres, auto-scroll, a night theme.

| Essential | Altitude | Effort (power meter) | Cardio (heart rate only) | Night |
|:-:|:-:|:-:|:-:|:-:|
| ![Essential page](screens/ride-page1.png) | ![Altitude page](screens/ride-page2.png) | ![Effort page](screens/effort-power.png) | ![Cardio page](screens/effort-cardio.png) | ![Night theme](screens/ride-page1-night.png) |

- **Barometric altitude and D+**: the barometer's bias calibrated on the GNSS with a Kalman filter, D+ from the
  pressure only (pressure spikes rejected), gradient over the last 40 m, climbing speed, the last 5 km profile
  ([ALTITUDE.md](ALTITUDE.md)).
- **Effort**: 3 s power in the colour of its zone (FTP and zones set from the app), ride averages, heart rate with
  its zone, cadence; with a heart rate sensor only, the same page for the heart rate.

## Route, map and climbs

A GPX route sent from Musette over BLE (or over USB), the climbs found by the app when it builds the route.

| Map, around the rider | Whole route | Off route | Climbs | In a climb |
|:-:|:-:|:-:|:-:|:-:|
| ![Map page](screens/route-map-1km.png) | ![Whole route](screens/route-map-whole.png) | ![Off-route alert](screens/route-off.png) | ![Climbs list](screens/climbs-list.png) | ![In a climb](screens/climbs-in.png) |

- **Map page** turned to the heading, the part done in grey, scale bar from 50 m to 1 km, then the whole route, remaining distance;
  drawn in 28–47 ms on the device. The whole-route view marks the start with a green pennant and the finish with a
  chequered flag, both visible on loops too.
- **Permanent global atlas**: geographic context from Natural Earth (country outlines, rivers and city names), selected
  and installed in Musette independently of the route, up to 512 KiB. It is drawn beneath the detailed corridor and
  the route at every zoom, with simplification and label collisions handled for the scale. Corridor area fills sit
  below atlas lines; detailed corridor lines and the route stay above them. Changing a route
  keeps the atlas. Interrupted installation keeps the previous atlas, or the complete new one after atomic rename.
  The 13 regional packs also contain major roads, departmental boundaries, lake outlines and places from 2,000
  inhabitants. They use the same 512 KiB limit; France and Europe retain their lighter overview.
  Musette can also prepare a manual geographic selection from OSM with automatic detail to fit the available
  atlas budget. Precise OCAT v2 adds smaller roads, paths, streams and tracks with approximately metre-scale
  coordinate precision; v1 included packs remain supported. The handshake advertises the supported atlas version.
- **Off-route alert** beyond 50 m, with the distance to the route.
- **Climbs**: the last one done, the next ones with their distance; in a climb, distance, D+ and time left to the
  top, its profile coloured by gradient with the rider on it.
- **Free ride**: set the route aside from the menu, even mid-ride, without deleting it.
- **Background map** around the route (roads, paths, water, forests, villages from OpenStreetMap), made and sent by
  Musette after the route, as detailed as the device has room for; a banner shows what is received.

## Sensors

| Sensors | Search | Power meter calibration |
|:-:|:-:|:-:|
| ![Sensors menu](screens/sensors.png) | ![Sensor search](screens/sensor-scan.png) | ![Calibration](screens/calibrate-done.png) |

- **BLE** heart rate, speed / cadence and power, searched and paired from the device.
- **ANT+** through the nRF co-processor (written, tested on the PC; still to try with a real sensor).
- Power meter zero offset calibration. A sensor lost mid-ride keeps its place with "--" and a banner.
- **Sensor batteries**: the level (BLE, some ANT+ straps) or the state (ANT+) next to each connected sensor; a
  low one told by a banner once, and again at the start of each ride; written in the ride (FIT `device_info`).
- **BLE remotes** (cheap phone remotes, HID over GATT, including those that fake a touchscreen): paired from
  Sensors › Remote, then each button learned for a key by pressing it twice. They press the keys on every screen,
  and the bond is kept, so they reconnect at power-on. Tried with a Yiser-J6.

## Recording you can trust

| Home | Pause menu | Ride saved | Rides on the device |
|:-:|:-:|:-:|:-:|
| ![Home](screens/route-home.png) | ![Pause menu](screens/pause-menu.png) | ![Ride saved](screens/saved.png) | ![Rides](screens/rides.png) |

- **Auto-pause** below 1.5 km/h by default, with automatic resume at or above the threshold. Enable/disable it
  and set the threshold (0.1–10 km/h) in Musette's Sortie settings. A wheel sensor takes priority over GPS speed;
  unknown speed preserves the current state, and a manual pause always needs a manual resume. During an automatic
  pause the main key is "Reprendre": the timer restarts and stays on until the rider has moved; the top key ends the
  ride ("Terminer…", the map page keeps its zoom there).
- **Moving time and total elapsed time** kept separately in the FIT file; average speed uses moving time.
  With auto-pause disabled, the timer runs until manually paused.
- **FIT files that survive a power cut**: appended every 10 s, an interrupted ride closed and offered again at the
  next power-on; tested by cutting the power at every flash operation of a ride (PC) and by random resets on the
  device. Files checked with the Garmin FIT SDK.
- A ride paused at power-off, or the last finished one until the app has it (end screen, or "Sorties enregistrées"
  › "Actions…"), can be resumed; a ride started by mistake is erased.
- **Speed shown averaged over 3 s** (GPS or wheel sensor): the receiver's ±1 km/h second-to-second noise no longer
  makes it flicker. The FIT file keeps the raw speed, as the vendor firmware does (same noise in its rides).
- **Automatic power off** after a while without moving, during a ride or left on after it (not while the app is
  linked, charging or pairing a sensor), announced a minute before, a ride in progress kept to resume.
- Storage full handled: rides first, logs give way, a point every 5 s when nearly full.
- **GPS time written back to the RTC**, time zone as a POSIX rule with summer time.
- Charging screen, battery and storage status always in the top bar.

## Companion app (Musette, over BLE)

Settings, routes (with their climbs and background map) sent to the device, rides listed, downloaded and
acknowledged; the device tells the app its free room (`DeviceInfo`). The file
formats and the protocol are shared crates in the MIT [musette](https://github.com/enavarro222/musette)
repository.
