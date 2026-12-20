//! Comprehensive non-mutating unit & protocol verification tests for `mygigacore::hw`.
//!
//! Strictly adheres to hardware safety: NEVER mutates real EC, WMI, Registry, or HID hardware state.

use mygigacore::hw::*;

fn assert_send_sync<T: Send + Sync + Clone>() {}

#[test]
fn controller_is_send_sync_clone() {
    assert_send_sync::<HardwareController>();
}

#[test]
fn lamparray_control_report_is_51_bytes() {
    let claim = build_lamparray_control_report(false);
    assert_eq!(claim.len(), LAMPARRAY_REPORT_LEN);
    assert_eq!(LAMPARRAY_REPORT_LEN, 51);
    assert_eq!(claim[0], 0x06);
    assert_eq!(claim[1], 0x00);
    assert!(claim[2..].iter().all(|&b| b == 0));

    let release = build_lamparray_control_report(true);
    assert_eq!(release[0], 0x06);
    assert_eq!(release[1], 0x01);
    assert!(release[2..].iter().all(|&b| b == 0));
}

#[test]
fn lamparray_range_update_matches_ga6cvh_51_byte_spec() {
    let pkt = build_lamparray_range_update_report(RgbColor::new(100, 200, 50), 50, true, 1);
    assert_eq!(pkt.len(), 51);
    assert_eq!(pkt[0], 0x05); // ReportID = LampRangeUpdateReport
    assert_eq!(pkt[1], 0x01); // LAMP_UPDATE_COMPLETE
    assert_eq!(&pkt[2..=3], &[0x00, 0x00]); // LampIdStart = 0
    assert_eq!(&pkt[4..=5], &[0x00, 0x00]); // LampIdEnd = 0 (single-zone LampCount=1)
    assert_eq!(&pkt[6..=8], &[50, 100, 25]); // 50% scaled RGB
    assert_eq!(pkt[9], 0xFF); // IntensityUpdateChannel = 0xFF when active
    assert!(pkt[10..].iter().all(|&b| b == 0));

    // Multi-zone range test (e.g. 4 zones -> LampIdEnd = 3)
    let multi_zone = build_lamparray_range_update_report(RgbColor::CYAN, 100, true, 4);
    assert_eq!(&multi_zone[2..=3], &[0x00, 0x00]);
    assert_eq!(&multi_zone[4..=5], &[0x03, 0x00]);
    assert_eq!(&multi_zone[6..=8], &[0, 212, 255]);
    assert_eq!(multi_zone[9], 0xFF);

    // Off / zero-brightness produces zero intensity
    let off_pkt = build_lamparray_range_update_report(RgbColor::CYAN, 80, false, 1);
    assert_eq!(&off_pkt[6..=9], &[0, 0, 0, 0x00]);

    let zero_bright = build_lamparray_range_update_report(RgbColor::CYAN, 0, true, 1);
    assert_eq!(&zero_bright[6..=9], &[0, 0, 0, 0x00]);

    // 1% brightness on dim color preserves at least 1 LSB on peak channel
    let dim = build_lamparray_range_update_report(RgbColor::new(10, 0, 0), 1, true, 1);
    assert_eq!(&dim[6..=9], &[1, 0, 0, 0xFF]);
}

#[test]
fn lamparray_multi_update_report_matches_51_byte_spec() {
    let pkt = build_lamparray_multi_update_report(RgbColor::new(200, 100, 50), 100, true);
    assert_eq!(pkt.len(), 51);
    assert_eq!(pkt[0], 0x04);
    assert_eq!(pkt[1], 0x01); // LampCount = 1
    assert_eq!(pkt[2], 0x01); // LAMP_UPDATE_COMPLETE
    assert_eq!(&pkt[3..=4], &[0x00, 0x00]); // LampIds[0] = 0
    assert_eq!(&pkt[19..=22], &[200, 100, 50, 0xFF]);
    assert!(pkt[23..].iter().all(|&b| b == 0));
}

#[test]
fn parse_live_ga6cvh_lamparray_attributes_dump() {
    // Exact live bytes captured from GA6CVH VID_0414&PID_8105 MI_04 ReportID 0x01
    let mut live_dump = [0u8; 51];
    let prefix: [u8; 23] = [
        0x01, 0x01, 0x00, 0xE0, 0x2E, 0x00, 0x00, 0x80, 0x3E, 0x00, 0x00, 0xD0, 0x07, 0x00, 0x00,
        0x06, 0x00, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00,
    ];
    live_dump[..23].copy_from_slice(&prefix);

    let attrs = parse_lamparray_attributes(&live_dump).expect("valid attributes report");
    assert_eq!(attrs.lamp_count, 1);
    assert_eq!(attrs.width_um, 12_000);
    assert_eq!(attrs.height_um, 16_000);
    assert_eq!(attrs.depth_um, 2_000);
    assert_eq!(attrs.lamp_array_kind, 6);
    assert_eq!(attrs.min_update_interval_us, 100);

    // Reject wrong report ID or truncated buffer
    assert!(parse_lamparray_attributes(&[0x05; 51]).is_none());
    assert!(parse_lamparray_attributes(&[0x01; 10]).is_none());
}

#[test]
fn legacy_ite_packets_and_animation_frames_work() {
    let mut cfg = KeyboardBacklightConfig {
        effect: LightingEffect::Static,
        color: RgbColor::AMBER,
        brightness: 100,
        speed: 8,
        restore_on_wake: true,
        keep_awake_on_idle: false,
    };

    let feat = build_gigabyte_hid_feature_packet(&cfg);
    assert_eq!(feat, [0x00, 0x08, 0x02, 0x01, 3, 50, 0x08, 0x01, 0x01]);
    let col = build_gigabyte_hid_color_packet(&cfg);
    assert_eq!(
        col,
        [
            0x00,
            0x14,
            0x00,
            0x08,
            RgbColor::AMBER.r,
            RgbColor::AMBER.g,
            RgbColor::AMBER.b,
            0,
            0
        ]
    );

    // Breathing starts at trough (0 ms) and peaks mid-period
    cfg.effect = LightingEffect::Breathing;
    cfg.speed = 10; // period = 5650 - 4500 = 1150 ms -> peak around 575 ms
    let (_, b_start, active_start) = compute_animation_frame(&cfg, 0);
    assert_eq!(b_start, 0);
    assert!(!active_start);
    let (c_mid, b_mid, active_mid) = compute_animation_frame(&cfg, 575);
    assert!(active_mid);
    assert!(b_mid >= 95);
    assert_eq!(c_mid, RgbColor::AMBER);

    // Cycling rotates hues across time
    cfg.effect = LightingEffect::Cycling;
    cfg.speed = 10; // period = 2000 ms
    let (c0, _, a0) = compute_animation_frame(&cfg, 0);
    let (c1, _, a1) = compute_animation_frame(&cfg, 700);
    assert!(a0 && a1);
    assert_ne!(c0, c1);

    // Off disables output completely
    cfg.effect = LightingEffect::Off;
    assert_eq!(
        compute_animation_frame(&cfg, 500),
        (RgbColor::OFF, 0, false)
    );
}

#[test]
fn keyboard_keep_awake_on_idle_worker_scheduling_rules() {
    let mut cfg = KeyboardBacklightConfig::default();
    assert!(!cfg.keep_awake_on_idle);
    assert_eq!(cfg.effect, LightingEffect::Static);
    // Static without keep_awake_on_idle spawns ZERO background threads (0% CPU)
    assert!(!cfg.needs_background_worker());
    assert_eq!(cfg.worker_tick_interval_ms(), None);

    // Static WITH keep_awake_on_idle schedules the 4-second zero-flicker keep-alive worker
    cfg.keep_awake_on_idle = true;
    assert!(cfg.needs_background_worker());
    assert_eq!(
        cfg.worker_tick_interval_ms(),
        Some(KEYBOARD_KEEPALIVE_INTERVAL_MS)
    );
    assert_eq!(KEYBOARD_KEEPALIVE_INTERVAL_MS, 4_000);

    // Zero brightness, black color, or Off MUST disable the worker even if keep_awake_on_idle is true
    cfg.brightness = 0;
    assert!(!cfg.needs_background_worker());
    assert_eq!(cfg.worker_tick_interval_ms(), None);

    cfg.brightness = 80;
    cfg.color = RgbColor::OFF;
    assert!(!cfg.needs_background_worker());

    cfg.color = RgbColor::CYAN;
    cfg.effect = LightingEffect::Off;
    assert!(!cfg.needs_background_worker());

    // Animated modes run at 25 Hz (40 ms) regardless of keep_awake_on_idle
    cfg.effect = LightingEffect::Breathing;
    assert!(cfg.needs_background_worker());
    assert_eq!(
        cfg.worker_tick_interval_ms(),
        Some(KEYBOARD_ANIMATION_INTERVAL_MS)
    );
}

#[test]
fn fan_mode_wmi_sequences_match_ga6cvh_spec() {
    assert_eq!(
        FanMode::Silent.wmi_sequence(),
        &[
            ("SetFanModeNotify", 0),
            ("SetFixedFanStatus", 0),
            ("SetStepFanStatus", 0),
            ("SetAutoFanStatus", 0),
            ("SetNvThermalTarget", 1),
        ]
    );
    assert_eq!(
        FanMode::Balanced.wmi_sequence(),
        &[
            ("SetFanModeNotify", 1),
            ("SetFixedFanStatus", 0),
            ("SetStepFanStatus", 0),
            ("SetAutoFanStatus", 0),
            ("SetNvThermalTarget", 0),
        ]
    );
    assert_eq!(
        FanMode::Performance.wmi_sequence(),
        &[
            ("SetFanModeNotify", 2),
            ("SetFixedFanStatus", 0),
            ("SetStepFanStatus", 0),
            ("SetAutoFanStatus", 1),
            ("SetNvThermalTarget", 0),
        ]
    );
    assert_eq!(
        FanMode::TurboMax.wmi_sequence(),
        &[
            ("SetFanModeNotify", 3),
            ("SetAutoFanStatus", 0),
            ("SetNvThermalTarget", 0),
            ("SetFixedFanSpeed", 229),
            ("SetGPUFanDuty", 229),
            ("SetStepFanStatus", 1),
            ("SetFixedFanStatus", 1),
        ]
    );
}

#[test]
fn ec_16_step_duty_table_conversion() {
    assert_eq!(percent_to_ec_duty(0), 0);
    assert_eq!(percent_to_ec_duty(1), 57);
    assert_eq!(percent_to_ec_duty(25), 57);
    assert_eq!(percent_to_ec_duty(80), 183);
    assert_eq!(percent_to_ec_duty(100), 229);
    assert_eq!(ec_duty_to_percent(0), 0);
    assert_eq!(ec_duty_to_percent(229), 100);

    let mut prev = 0;
    for pct in 0..=100 {
        let raw = percent_to_ec_duty(pct);
        assert!(raw >= prev, "duty table must be monotonic at {pct}%");
        prev = raw;
    }
}

#[test]
fn smart_auto_hysteresis_prevents_oscillation_and_respects_dwell() {
    let mut smart = SmartAutoProfile::with_defaults();

    // First sample at 50°C initializes immediately to Silent
    assert_eq!(
        smart.evaluate(Some(50.0), Some(46.0), 0),
        Some(FanMode::Silent)
    );
    assert_eq!(smart.current_mode(), FanMode::Silent);

    // Crossing upward threshold (62°C -> 64°C) starts 2000ms ramp-up dwell timer
    assert_eq!(smart.evaluate(Some(64.0), Some(55.0), 1_000), None);
    assert_eq!(smart.evaluate(Some(64.0), Some(55.0), 2_500), None);
    // At t=3000ms (2000ms elapsed since 1000ms), transitions cleanly to Balanced
    assert_eq!(
        smart.evaluate(Some(64.0), Some(55.0), 3_000),
        Some(FanMode::Balanced)
    );

    // Hovering inside hysteresis deadband (55°C..61°C) NEVER oscillates back to Silent
    for t in [5_000, 10_000, 20_000] {
        assert_eq!(smart.evaluate(Some(56.0), Some(54.5), t), None);
        assert_eq!(smart.current_mode(), FanMode::Balanced);
    }

    // Dropping to <= 54°C requires full 8000ms cooldown dwell before stepping down to Silent
    assert_eq!(smart.evaluate(Some(52.0), None, 25_000), None); // dGPU sleeping (None)
    assert_eq!(smart.evaluate(Some(52.0), None, 32_900), None);
    assert_eq!(
        smart.evaluate(Some(52.0), None, 33_000),
        Some(FanMode::Silent)
    );
}

#[test]
fn smart_auto_emergency_turbo_ceiling_triggers_immediately() {
    let mut smart = SmartAutoProfile::with_defaults();
    smart.reset(FanMode::Performance);

    // Instant spike to 91°C (>= 90°C ceiling) must jump immediately without waiting for dwell
    assert_eq!(
        smart.evaluate(Some(91.5), Some(80.0), 1_000),
        Some(FanMode::TurboMax)
    );

    // Stays in TurboMax while above 82°C downward threshold
    assert_eq!(smart.evaluate(Some(85.0), Some(79.0), 12_000), None);

    // Cooldown below 82°C waits 8000ms before stepping down to Performance
    assert_eq!(smart.evaluate(Some(79.0), Some(74.0), 15_000), None);
    assert_eq!(
        smart.evaluate(Some(79.0), Some(74.0), 23_000),
        Some(FanMode::Performance)
    );
}

#[test]
fn telemetry_parsing_and_ga6cvh_battery_watts() {
    // Sleeping dGPU returns 0 from getGpuTemp1 -> None
    assert_eq!(normalize_ec_temp_c(0), None);
    assert_eq!(normalize_ec_temp_c(58), Some(58.0));
    assert_eq!(normalize_ec_temp_c(135), None);

    // RPM endianness guard
    assert_eq!(normalize_ec_rpm(0), Some(0));
    assert_eq!(normalize_ec_rpm(2850), Some(2850));
    // Big-endian swapped 3200 RPM (0x0C80 swapped -> 0x800C = 32780)
    assert_eq!(normalize_ec_rpm(0x800C), Some(3200));
    assert_eq!(normalize_ec_rpm(-1), None);

    // Live GA6CVH battery discharge reading: 29514 mW -> -29.514 W
    let w_dis = compute_battery_rate_watts(false, true, Some(0), Some(29_514)).unwrap();
    assert!((w_dis - (-29.514)).abs() < 0.01);

    let w_chg = compute_battery_rate_watts(true, false, Some(42_500), Some(0)).unwrap();
    assert!((w_chg - 42.5).abs() < 0.01);

    // ACPI unknown sentinel 0x80000000
    assert_eq!(
        compute_battery_rate_watts(false, true, None, Some(0x8000_0000)),
        Some(0.0)
    );

    let mut t = HardwareTelemetry {
        ac_online: Some(false),
        battery_rate_watts: Some(-29.514),
        ..Default::default()
    };
    assert_eq!(t.power_pill_fr(), "-29.5 W");
    t.ac_online = Some(true);
    t.battery_rate_watts = Some(0.0);
    assert_eq!(t.power_pill_fr(), "Secteur (AC)");
}

#[test]
fn battery_charge_limit_ga6cvh_policy_4_and_0() {
    assert_eq!(
        BatteryChargeLimit::Desktop60.wmi_sequence(),
        [("SetChargePolicy", 4), ("SetChargeStop", 60)]
    );
    assert_eq!(
        BatteryChargeLimit::Balanced80.wmi_sequence(),
        [("SetChargePolicy", 4), ("SetChargeStop", 80)]
    );
    assert_eq!(
        BatteryChargeLimit::Full100.wmi_sequence(),
        [("SetChargePolicy", 0), ("SetChargeStop", 100)]
    );

    // Live GA6CVH values: GetChargePolicy() == 4, GetChargeStop() == 80
    assert_eq!(
        BatteryChargeLimit::from_wmi_policy_and_stop(4, 80),
        Some(BatteryChargeLimit::Balanced80)
    );
    assert_eq!(
        BatteryChargeLimit::from_wmi_policy_and_stop(4, 60),
        Some(BatteryChargeLimit::Desktop60)
    );
    assert_eq!(
        BatteryChargeLimit::from_wmi_policy_and_stop(0, 80),
        Some(BatteryChargeLimit::Full100)
    );
}

#[test]
fn readonly_live_probe_and_error_formatting_never_panic() {
    let ctrl = HardwareController::new();
    let _admin = ctrl.is_admin();
    let caps = ctrl.probe_capabilities();
    assert!(!caps.model_name.is_empty());

    let telemetry = ctrl
        .read_telemetry()
        .expect("read_telemetry degrades gracefully");
    let _pill = telemetry.power_pill_fr();

    // Strictly read-only HID LampArray ReportID 0x01 attributes check (zero LED mutation)
    if caps.keyboard_hid_supported {
        let attrs = ctrl
            .read_keyboard_lamparray_attributes()
            .expect("read_keyboard_lamparray_attributes succeeds cleanly");
        if let Some(a) = attrs {
            assert!(a.lamp_count >= 1);
        }
    }

    // Strictly read-only WMI battery charge limit check
    if ctrl.is_admin() && caps.battery_limit_support.supported {
        let limit = ctrl
            .get_battery_charge_limit()
            .expect("get_battery_charge_limit succeeds cleanly");
        assert!(limit.is_some());
    }

    // Verify non-admin error helper formatting without invoking any hardware setter
    let err = HwError::admin_required("test WMI");
    assert!(err.is_admin_required());
    assert!(err.message_fr().contains("Administrateur"));

    // If running non-admin, verify privileged WMI writes immediately return AdminRequired without touching hardware
    if !ctrl.is_admin() {
        assert!(ctrl
            .apply_fan_mode(FanMode::Balanced)
            .unwrap_err()
            .is_admin_required());
        assert!(ctrl
            .set_battery_charge_limit(BatteryChargeLimit::Balanced80)
            .unwrap_err()
            .is_admin_required());
    }
}

// ===========================================================================
// Phase 2 — MyGiga v2.0 Manual Fan Curve Engine & EC Failsafe Tests
// ===========================================================================

#[test]
fn curve_presets_are_valid_monotonic_and_safety_compliant() {
    let expected_labels = ["Silencieux", "Linéaire", "Gaming", "Max 100%"];
    for (preset, &expected_fr) in FanCurvePreset::ALL.iter().zip(expected_labels.iter()) {
        assert_eq!(preset.label_fr(), expected_fr);
        let pts = preset.points();
        assert!((MIN_CURVE_POINTS..=MAX_CURVE_POINTS).contains(&pts.len()));
        validate_curve_points(&pts).expect("built-in preset must pass strict curve validation");
    }

    assert_eq!(
        EC_FAILSAFE_AUTO_SEQUENCE,
        &[
            ("SetFixedFanStatus", 0),
            ("SetStepFanStatus", 0),
            ("SetAutoFanStatus", 1),
        ]
    );
}

#[test]
fn curve_sanitization_enforces_4_to_8_points_monotonicity_and_safety_floor() {
    // Unsorted, only 2 points, non-monotonic dip, and unsafe low duties at 86°C / 92°C
    let raw = vec![
        CurvePoint::new(92, 30),
        CurvePoint::new(45, 40),
        CurvePoint::new(45, 25), // duplicate temp
        CurvePoint::new(86, 20), // violates >=85°C >=80% safety floor & dips below 40%
    ];
    let clean = sanitize_curve_points(&raw);
    validate_curve_points(&clean).expect("sanitized curve must always be 100% valid");

    // Too many points (11 points) -> downsampled cleanly to MAX_CURVE_POINTS (8)
    let many: Vec<CurvePoint> = (0..11)
        .map(|i| CurvePoint::new(30 + i * 6, 10 + i * 8))
        .collect();
    let reduced = sanitize_curve_points(&many);
    assert_eq!(reduced.len(), MAX_CURVE_POINTS);
    validate_curve_points(&reduced).expect("downsampled 8-point curve must pass validation");
}

#[test]
fn mandatory_thermal_safety_floor_never_allows_unsafe_duty() {
    // Even if a user supplies points all below 80°C at 0% duty:
    let zero_curve = vec![
        CurvePoint::new(30, 0),
        CurvePoint::new(45, 0),
        CurvePoint::new(60, 0),
        CurvePoint::new(75, 0),
    ];

    assert_eq!(interpolate_curve_duty(&zero_curve, 55.0), 0);
    assert_eq!(interpolate_curve_duty(&zero_curve, 84.9), 0);
    // >= 85°C MUST clamp to >= 80%
    assert!(interpolate_curve_duty(&zero_curve, 85.0) >= 80);
    assert!(interpolate_curve_duty(&zero_curve, 88.5) >= 80);
    // >= 90°C MUST clamp to 100% (229 raw EC)
    assert_eq!(interpolate_curve_duty(&zero_curve, 90.0), 100);
    assert_eq!(
        percent_to_ec_duty(interpolate_curve_duty(&zero_curve, 90.0)),
        GIGABYTE_MAX_FAN_DUTY
    );
    assert_eq!(interpolate_curve_duty(&zero_curve, 98.0), 100);

    // V2_SPEC §2.1: 0-RPM fan-off (`0` raw EC) allowed only < 50°C; >= 50°C enforces 57 (~25%) min spin floor
    let mut zero_cfg = ManualFanCurveConfig {
        enabled: true,
        linked: false,
        cpu_curve: zero_curve.clone(),
        gpu_curve: zero_curve,
        hysteresis_c: 2,
        max_ramp_step_pct: 100,
        poll_interval_ms: 1_500,
    };
    let mut eval = ManualCurveEvaluator::new(zero_cfg.clone());
    let cool = eval.evaluate(Some(44.0), Some(42.0));
    assert_eq!(cool.cpu_raw_duty, 0);
    assert_eq!(cool.gpu_raw_duty, 0);

    let warm = eval.evaluate(Some(55.0), Some(52.0));
    assert_eq!(warm.cpu_raw_duty, 57);
    assert_eq!(warm.gpu_raw_duty, 57);

    let hot_85 = eval.evaluate(Some(85.0), Some(60.0));
    assert!(hot_85.cpu_raw_duty >= 183);
    assert!(hot_85.safety_override_active);

    zero_cfg.linked = true;
    eval.set_config(zero_cfg);
    let hot_90 = eval.evaluate(Some(70.0), Some(90.5));
    assert_eq!(hot_90.cpu_raw_duty, 229);
    assert_eq!(hot_90.gpu_raw_duty, 229);
}

#[test]
fn manual_curve_evaluator_independent_linked_hysteresis_and_ramp_smoothing() {
    let mut cfg = FanCurvePreset::Linear.to_config();
    cfg.enabled = true;
    cfg.linked = false;
    cfg.hysteresis_c = 4;
    cfg.max_ramp_step_pct = 10;

    let mut eval = ManualCurveEvaluator::new(cfg.clone());

    // Initial tick at CPU=50°C (Linear -> 35%), GPU=None (D3cold sleeping -> 35°C -> 20%)
    let t0 = eval.evaluate(Some(50.0), None);
    assert_eq!(t0.cpu_duty_pct, 35);
    assert_eq!(t0.gpu_duty_pct, 20);
    assert!(!t0.safety_override_active);

    // CPU heats to 75°C (Linear target = 65%), ramp smoothing caps step to +10% per tick (35 -> 45 -> 55 -> 65)
    let t1 = eval.evaluate(Some(75.0), None);
    assert_eq!(t1.cpu_duty_pct, 45);
    let t2 = eval.evaluate(Some(75.0), None);
    assert_eq!(t2.cpu_duty_pct, 55);
    let t3 = eval.evaluate(Some(75.0), None);
    assert_eq!(t3.cpu_duty_pct, 65);

    // Cooling slightly by 3°C (75 -> 72°C, inside 4°C hysteresis deadband) holds 65% steady without hunting
    let t4 = eval.evaluate(Some(72.0), None);
    assert_eq!(t4.cpu_duty_pct, 65);

    // Sudden thermal spike to 91°C bypasses ramp smoothing immediately -> 100% (229 raw EC) on BOTH fans!
    let t5 = eval.evaluate(Some(91.0), None);
    assert_eq!(t5.cpu_duty_pct, 100);
    assert_eq!(t5.gpu_duty_pct, 100);
    assert_eq!(t5.cpu_raw_duty, 229);
    assert_eq!(t5.gpu_raw_duty, 229);
    assert!(t5.safety_override_active);

    // Linked mode synchronizes both fans to max(CPU, GPU)
    cfg.linked = true;
    cfg.max_ramp_step_pct = 100;
    eval.set_config(cfg);
    let t_linked = eval.evaluate(Some(45.0), Some(75.0));
    assert_eq!(t_linked.cpu_duty_pct, t_linked.gpu_duty_pct);
    assert_eq!(t_linked.cpu_duty_pct, 65);
}

mod mock_curve_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    struct MockCurveBackend {
        temps: Mutex<(Option<f32>, Option<f32>)>,
        engage_calls: AtomicUsize,
        write_calls: AtomicUsize,
        failsafe_calls: AtomicUsize,
        last_written: Mutex<(u8, u8)>,
    }

    impl MockCurveBackend {
        fn new(cpu_c: f32, gpu_c: f32) -> Arc<Self> {
            Arc::new(Self {
                temps: Mutex::new((Some(cpu_c), Some(gpu_c))),
                engage_calls: AtomicUsize::new(0),
                write_calls: AtomicUsize::new(0),
                failsafe_calls: AtomicUsize::new(0),
                last_written: Mutex::new((0, 0)),
            })
        }
    }

    impl ManualCurveBackend for MockCurveBackend {
        fn check_privilege(&self) -> Result<(), HwError> {
            Ok(())
        }

        fn read_sensors(&self) -> Result<EcSensorSample, HwError> {
            let (c, g) = *self.temps.lock().unwrap();
            Ok((c, g, Some(2800), Some(3100)))
        }

        fn engage(&self, initial_cpu_raw: u8, initial_gpu_raw: u8) -> Result<(), HwError> {
            self.engage_calls.fetch_add(1, Ordering::SeqCst);
            *self.last_written.lock().unwrap() = (initial_cpu_raw, initial_gpu_raw);
            Ok(())
        }

        fn write_duties(&self, cpu_raw: Option<u8>, gpu_raw: Option<u8>) -> Result<(), HwError> {
            self.write_calls.fetch_add(1, Ordering::SeqCst);
            let mut lw = self.last_written.lock().unwrap();
            if let Some(c) = cpu_raw {
                lw.0 = c;
            }
            if let Some(g) = gpu_raw {
                lw.1 = g;
            }
            Ok(())
        }

        fn restore_auto_failsafe(&self) -> Result<(), HwError> {
            self.failsafe_calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    #[test]
    fn background_worker_writes_only_on_change_and_stop_restores_ec_failsafe() {
        let backend = MockCurveBackend::new(50.0, 50.0);
        let ctrl = HardwareController::with_curve_backend(backend.clone());

        let mut cfg = FanCurvePreset::Linear.to_config();
        cfg.enabled = true;
        cfg.max_ramp_step_pct = 100;
        cfg.poll_interval_ms = 500;

        let status = ctrl.start_manual_fan_curve(cfg.clone()).unwrap();
        assert!(status.active);
        assert_eq!(backend.engage_calls.load(Ordering::SeqCst), 1);

        // Wait across >1 poll tick with unchanged 50°C temps -> ZERO redundant duty writes!
        std::thread::sleep(Duration::from_millis(650));
        assert_eq!(backend.write_calls.load(Ordering::SeqCst), 0);

        // Simulate CPU heating to 91°C and wake worker immediately via update_manual_fan_curve
        *backend.temps.lock().unwrap() = (Some(91.0), Some(50.0));
        ctrl.update_manual_fan_curve(cfg).unwrap();
        std::thread::sleep(Duration::from_millis(120));

        assert!(backend.write_calls.load(Ordering::SeqCst) >= 1);
        let live = ctrl.manual_curve_status();
        assert_eq!(live.applied_cpu_raw_duty, 229);
        assert!(live.safety_override_active);

        // Explicit stop_manual_fan_curve restores automatic EC control once
        ctrl.stop_manual_fan_curve().unwrap();
        assert!(!ctrl.is_manual_fan_curve_active());
        assert_eq!(backend.failsafe_calls.load(Ordering::SeqCst), 1);

        // Dropping controller afterwards must NOT double-trigger failsafe
        drop(ctrl);
        assert_eq!(backend.failsafe_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn dropping_last_controller_clone_always_triggers_ec_auto_fan_failsafe() {
        // 1. Idle controller drop performs zero hardware writes
        let idle_backend = MockCurveBackend::new(45.0, 45.0);
        let idle_ctrl = HardwareController::with_curve_backend(idle_backend.clone());
        drop(idle_ctrl);
        assert_eq!(idle_backend.failsafe_calls.load(Ordering::SeqCst), 0);

        // 2. Active manual curve across cloned controllers (UI + background bridge) triggers failsafe when last clone drops
        let active_backend = MockCurveBackend::new(65.0, 65.0);
        let ctrl_ui = HardwareController::with_curve_backend(active_backend.clone());
        let ctrl_bridge = ctrl_ui.clone();

        let mut cfg = FanCurvePreset::Gaming.to_config();
        cfg.enabled = true;
        ctrl_ui.start_manual_fan_curve(cfg).unwrap();
        assert!(ctrl_bridge.is_manual_fan_curve_active());

        // Dropping first clone leaves worker alive
        drop(ctrl_ui);
        assert_eq!(active_backend.failsafe_calls.load(Ordering::SeqCst), 0);
        assert!(ctrl_bridge.is_manual_fan_curve_active());

        // Dropping final clone MUST stop worker & execute Hardware EC Failsafe!
        drop(ctrl_bridge);
        assert_eq!(active_backend.failsafe_calls.load(Ordering::SeqCst), 1);
    }
}
