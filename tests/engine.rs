use b3_organ_lib::tables::wheel_frequency;

#[test]
fn known_tonewheel_frequencies() {
    // Wheel 1 is the lowest generator: C at 32.7 Hz; the setBfree formula with
    // the 85/104 gear pair gives exactly 20 * 2 * 85 / 104.
    assert!((wheel_frequency(1, 440.0) - 32.6923076923).abs() < 1e-6);
    // Wheel 49 is 48 semitones up (C5, 523.25 Hz nominal), same gear pair.
    assert!((wheel_frequency(49, 440.0) - 523.0769230769).abs() < 1e-6);
    // Wheel 10 is the tuning wheel: A1 = tuning / 8 = 55 Hz at A4 = 440.
    assert!((wheel_frequency(10, 440.0) - 55.0).abs() < 1e-6);
}
