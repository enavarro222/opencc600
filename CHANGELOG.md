# Changelog

What changes from one release to the next, for the people who ride with it. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); the firmware images are on the
[releases page](https://github.com/enavarro222/opencc600/releases).

## [Unreleased]

### Added

- Two beeps with the off-route banner, on or off in Musette apart from the keys' beeps.
- A start reminder: rolling on the home screen without a ride started, a "Tu roules ?" banner and a beep (never
  starts the ride on its own; off in Musette).
- The sensors' batteries in the sensors menu, a warning when one runs low, and their levels written in the ride.
- The last finished ride is resumed from the end screen or from the rides screen's contextual menu.
- A long press on the page key shows the map at its closest zoom; the key hint names the next page.
- The GEOID CC700 Pro, with the same image as the CC600 and CC700: a tap on a key's label clicks that key.
- A key's label shows inverted for a moment when pressed (key, remote or tap), so the press is seen at once.

### Changed

- The home menu no longer offers to resume a ride: it showed for any old ride.
- The speed shown is a 3 s average, steadier at a steady pace (the FIT keeps the raw speed).
- The device switches off when left still after a ride, not only during one.
- Back from the last ride's menu goes home, not to the rides screen.

### Fixed

- "End…" during an automatic pause no longer jumps back to the ride screen before the answer.
- CC700 Pro: switched off with a ride paused, it no longer fails at every boot (its Bluetooth lacked memory).

## [0.0.4] - 2026-11-03

### Added

- Configurable auto-pause and moving time; an automatic pause can be lifted from the ride screen.
- BLE remotes, as a second keypad.
- A permanent world atlas under the route map, a 50 m zoom level, the route's start and finish on the overview map.
- Guided visits and simulated sensors on the demo, now on the project's main page.
- The firmware version embedded in the image's descriptor.

### Changed

- The map follows the right pass of a road the route uses twice.
- The position marker on the map is a simple triangle.
- The ride's finish confirmation is labelled "save".
- New battery warning and charging colours.

### Fixed

- Climb distances are hidden while the GPS position is not reliable.

## [0.0.3] - 2026-10-23

### Added

- An "About" screen: version, build commit and a QR code to the project's page.
- A presentation page at the root of the project's site.

### Fixed

- Switching on from the charging screen works the first time; the logo shows until the sensors are up.

## [0.0.2] - 2026-10-23

### Added

- The background map sent by the Musette app is stored with its route.
- A progress banner for long operations.
- A sensor is paired from the list shown.

### Changed

- Faster transfers from the app (2 KB window, larger BLE buffers).
- The automatic backlight reaches its minimum in the dark.

### Fixed

- The GPS no longer stops for good after a burst of data; a fix without new data for 3 s is no longer valid.

## [0.0.1] - 2026-10-22

First release, installed next to the vendor firmware.

- Ride pages picked from what the device sees at the start (route, power meter, heart rate), large figures, a night
  theme from sunset to sunrise, automatic backlight.
- Barometric altitude and D+ calibrated on the GPS.
- GPX routes with a map turned to the heading, an off-route alert, the climbs ahead with distance, D+ and time to the
  top.
- BLE and ANT+ sensors: heart rate, speed / cadence, power with zones and zero offset calibration.
- Rides saved as FIT files that survive a power cut, resumable after a power off; a ride started by mistake is
  erased.
- The Musette companion app over BLE: settings, routes and rides.
- Automatic power off when stopped, key lock, charging and splash screens; the CC700 is supported too.

[Unreleased]: https://github.com/enavarro222/opencc600/compare/v0.0.4...HEAD
[0.0.4]: https://github.com/enavarro222/opencc600/compare/v0.0.3...v0.0.4
[0.0.3]: https://github.com/enavarro222/opencc600/compare/v0.0.2...v0.0.3
[0.0.2]: https://github.com/enavarro222/opencc600/compare/v0.0.1...v0.0.2
[0.0.1]: https://github.com/enavarro222/opencc600/releases/tag/v0.0.1
