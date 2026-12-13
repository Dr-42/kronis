---
name: kronis-watch-telemetry
description: >-
  Use when editing android/watch-probe (Kotlin Wear OS collector for OnePlus
  Watch 2R OPWWE234), crates/kronis-telemetry-hub, or the schema-2 wire
  protocol on TCP port 11210.
---

# Kronis Watch Telemetry & Hub Protocol

## Wire Protocol (TCP `0.0.0.0:11210`)
- Framing: `[4-byte big-endian u32 length][UTF-8 JSON payload]`.
- Max batch size ceiling: `64 MiB` (`67_108_864` bytes). Length `0` or over ceiling returns `error: bad length`.
- Hub accepts both `schema: 1` (`samples`) and `schema: 2` (`events`), returning UTF-8 `ok` or `error: <reason>`.
- Storage path: `telemetry/<sanitized_owner_id>/<sanitized_device_id>/<unix_day>.jsonl` (`unix_secs / 86_400`).
- **Hard rule:** Raw 50–100 Hz samples are stored only in JSONL/time stores and **never** written directly into `cr-sqlite`.

## OnePlus Watch 2R (`OPWWE234`, Wear OS 4 / SDK 34) Collector Contract
- Module: `android/watch-probe` (`applicationId "dev.kronis.watchprobe"`, `android.useAndroidX=false`, `minSdk 30`, `targetSdk 34`).
- Sensors & rates:
  - `TYPE_ACCELEROMETER` @ 50 Hz (`20_000 us`) -> `accel`
  - `TYPE_GYROSCOPE` @ 50 Hz (`20_000 us`) -> `gyro`
  - `TYPE_GAME_ROTATION_VECTOR` @ 10 Hz (`100_000 us`) -> `rot`
  - `TYPE_HEART_RATE` (onchange / 1 Hz max) -> `heart_rate`
  - `TYPE_STEP_COUNTER` (onchange) -> `steps`, `TYPE_STEP_DETECTOR` (onchange) -> `step`
  - `TYPE_LOW_LATENCY_OFFBODY_DETECT` -> `offbody`
  - `TYPE_WRIST_TILT_GESTURE` (type 26) -> `wrist_tilt`
  - `TYPE_SIGNIFICANT_MOTION` (type 17, one-shot trigger re-armed) -> `significant_motion`
  - BroadcastReceivers (`RECEIVER_NOT_EXPORTED` on API 33+): `screen`, `battery`
- Flush interval: `5_000 ms`, bounded retry queue `MAX_EVENTS = 50_000`.
- Wall-clock timestamp conversion: `wallNow - (elapsedRealtimeMs - timestampNs / 1_000_000L)`.

## Verification & Deploy
1. Hub: `cargo test -p kronis-telemetry-hub` and `cargo run -p kronis-telemetry-hub`.
2. Watch APK (Gradle CLI, no Android Studio): `cd android && ./gradlew :watch-probe:assembleDebug`.
3. ADB deploy: `adb install -r -t android/watch-probe/build/outputs/apk/debug/watch-probe-debug.apk` and check `adb logcat -s KRONIS_PROBE:V KRONIS_COLLECTOR:V`.
