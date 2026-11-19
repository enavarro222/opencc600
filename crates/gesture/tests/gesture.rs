use gesture::{Dir, Gesture, LONG_MS, Recognizer};

/// Feeds points every 20 ms from `t0`, then a release; returns every gesture told.
fn run(r: &mut Recognizer, t0: u64, points: &[(u16, u16)]) -> Vec<Gesture> {
    let mut out = Vec::new();
    let mut t = t0;
    for &p in points {
        out.extend(r.sample(t, Some(p)));
        t += 20;
    }
    out.extend(r.sample(t, None));
    out
}

#[test]
fn a_short_touch_is_a_tap_where_it_came_down() {
    let mut r = Recognizer::new();
    assert_eq!(run(&mut r, 0, &[(100, 200), (104, 203), (98, 199)]), vec![Gesture::Tap { x: 100, y: 200 }]);
}

#[test]
fn a_held_touch_is_one_long_press_told_while_held_and_no_tap() {
    let mut r = Recognizer::new();
    let held = vec![(50, 60); (LONG_MS / 20) as usize + 20];
    let mut out = Vec::new();
    for (i, &p) in held.iter().enumerate() {
        let g = r.sample(i as u64 * 20, Some(p));
        if g.is_some() {
            // told as soon as the hold is long enough, the finger still down
            assert!(i as u64 * 20 >= LONG_MS && (i as u64 - 1) * 20 < LONG_MS);
        }
        out.extend(g);
    }
    out.extend(r.sample(10_000, None));
    assert_eq!(out, vec![Gesture::Long { x: 50, y: 60 }]);
}

#[test]
fn swipes_follow_the_finger_along_the_axis_it_moved_most() {
    let mut r = Recognizer::new();
    assert_eq!(run(&mut r, 0, &[(200, 150), (160, 155), (110, 160)]), vec![Gesture::Swipe(Dir::Left)]);
    assert_eq!(run(&mut r, 1000, &[(30, 150), (90, 140), (150, 145)]), vec![Gesture::Swipe(Dir::Right)]);
    assert_eq!(run(&mut r, 2000, &[(120, 280), (125, 200), (118, 120)]), vec![Gesture::Swipe(Dir::Up)]);
    assert_eq!(run(&mut r, 3000, &[(120, 40), (110, 100), (130, 160)]), vec![Gesture::Swipe(Dir::Down)]);
}

#[test]
fn a_slow_swipe_is_still_a_swipe_and_a_sloppy_one_is_nothing() {
    let mut r = Recognizer::new();
    // longer than a long press, but moving: no long press, a swipe
    let slow: Vec<(u16, u16)> = (0..60).map(|i| (200 - i * 2, 150)).collect();
    assert_eq!(run(&mut r, 0, &slow), vec![Gesture::Swipe(Dir::Left)]);
    // moved 30 px: neither a tap nor a swipe
    assert_eq!(run(&mut r, 5000, &[(100, 100), (115, 100), (130, 100)]), vec![]);
    // went away and came back: not a tap either
    assert_eq!(run(&mut r, 6000, &[(100, 100), (130, 100), (100, 100)]), vec![]);
}

#[test]
fn no_finger_nothing() {
    let mut r = Recognizer::new();
    assert_eq!(r.sample(0, None), None);
    assert_eq!(r.sample(20, None), None);
}
