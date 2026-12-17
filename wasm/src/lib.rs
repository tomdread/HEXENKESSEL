// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 swtdr34mz (HEXENKESSEL), Tom Dread (WASM bridge)
//
// WebAssembly bridge for HEXENKESSEL's C++ DSP engine, matching the AudioWorklet ABI
// used by synths.artomos.org (worklet.js).

mod libc_shim;

#[repr(C)]
struct HkWrap {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn hkw_new(sample_rate: f32) -> *mut HkWrap;
    fn hkw_free(w: *mut HkWrap);
    fn hkw_reset(w: *mut HkWrap);
    fn hkw_nparam() -> i32;
    fn hkw_nkits() -> i32;
    fn hkw_nfactory_patterns() -> i32;
    fn hkw_set_param(w: *mut HkWrap, p: i32, v: f32);
    fn hkw_get_param(w: *const HkWrap, p: i32) -> f32;
    fn hkw_format_param(w: *const HkWrap, p: i32, out: *mut u8, cap: i32) -> i32;
    fn hkw_kit_name(idx: i32, out: *mut u8, cap: i32) -> i32;
    fn hkw_load_kit(w: *mut HkWrap, idx: i32);
    fn hkw_pattern_name(w: *const HkWrap, idx: i32, out: *mut u8, cap: i32) -> i32;
    fn hkw_select_pattern(w: *mut HkWrap, idx: i32, immediate: i32);
    fn hkw_reload_pattern(w: *mut HkWrap, idx: i32);
    fn hkw_trigger(w: *mut HkWrap, inst: i32, vel: f32, accent: i32);
    fn hkw_process(w: *mut HkWrap, l: *mut f32, r: *mut f32, n: i32, playing: i32, ppq: f64, bpm: f64);
    fn hkw_active_pattern(w: *const HkWrap) -> i32;
    fn hkw_selected_pattern(w: *const HkWrap) -> i32;
    fn hkw_step_now(w: *const HkWrap, inst: i32) -> i32;
    fn hkw_master_now(w: *const HkWrap) -> i32;
    fn hkw_meter(w: *const HkWrap, inst: i32) -> f32;
    fn hkw_reduction_db(w: *const HkWrap) -> f32;
    fn hkw_tempo_bpm(w: *const HkWrap) -> f32;
    fn hkw_set_mute(w: *mut HkWrap, mask: u32);
    fn hkw_get_mute(w: *const HkWrap) -> u32;
    fn hkw_set_roll(w: *mut HkWrap, mask: u32, beats: f32);
    fn hkw_get_roll(w: *const HkWrap) -> u32;
    fn hkw_step_get(w: *const HkWrap, pat: i32, inst: i32, step: i32) -> u32;
    fn hkw_step_set(w: *mut HkWrap, pat: i32, inst: i32, step: i32, f: i32, rep: i32, odds: i32, shift: i32);
    fn hkw_track_get(w: *const HkWrap, pat: i32, inst: i32) -> u32;
    fn hkw_track_set(w: *mut HkWrap, pat: i32, inst: i32, len: i32, scale: i32, dir: i32, shuffle: i32);
    fn hkw_master_len_get(w: *const HkWrap, pat: i32) -> i32;
    fn hkw_master_len_set(w: *mut HkWrap, pat: i32, len: i32);
    fn hkw_gacc_set(w: *mut HkWrap, pat: i32, step: i32, on: i32);
    fn hkw_clear_pattern(w: *mut HkWrap, pat: i32, track: i32);
    fn hkw_pattern_snapshot(w: *const HkWrap, pat: i32, out: *mut u8, cap: i32) -> i32;
}

const INST_NAMES: [&[u8]; 10] = [
    b"Bass Drum 1",
    b"BD 2",
    b"Machine",
    b"Snare Drum",
    b"Clap",
    b"Rimshot",
    b"Closed Hat",
    b"Open Hat",
    b"Crash",
    b"Ride",
];

#[repr(C)]
pub struct HexenkesselWasm {
    hk: *mut HkWrap,
    sr: f32,
    training: bool,
    pending_announce: bool,
    announce_buf: [u8; 256],
    announce_len: usize,
    shift_last_sample: u64,
    sample_clock: u64,
    kit_idx: u8,
    pattern_rev: u32,
    // Internal standalone transport
    run_internal: bool,
    internal_ppq: f64,
    // External MIDI clock transport (0xFA / 0xFC / 0xF8)
    midi_clock_running: bool,
    midi_clock_ppq: f64,
    midi_clock_bpm: f64,
    midi_clock_last_sample: u64,
    midi_clock_has_last: bool,
}

impl HexenkesselWasm {
    fn queue_text(&mut self, bytes: &[u8]) {
        let len = bytes.len().min(self.announce_buf.len() - 1);
        self.announce_buf[..len].copy_from_slice(&bytes[..len]);
        self.announce_buf[len] = 0;
        self.announce_len = len;
        self.pending_announce = true;
    }

    fn announce_param(&mut self, p: i32) {
        let mut tmp = [0u8; 256];
        let n = unsafe { hkw_format_param(self.hk, p, tmp.as_mut_ptr(), tmp.len() as i32) };
        if n > 0 {
            self.queue_text(&tmp[..n as usize]);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn hexenkessel_new(sample_rate: f32) -> *mut HexenkesselWasm {
    let sr = if sample_rate > 1000.0 { sample_rate } else { 44100.0 };
    let hk = unsafe { hkw_new(sr) };
    if hk.is_null() {
        return std::ptr::null_mut();
    }
    let state = Box::new(HexenkesselWasm {
        hk,
        sr,
        training: false,
        pending_announce: false,
        announce_buf: [0u8; 256],
        announce_len: 0,
        shift_last_sample: 0,
        sample_clock: 0,
        kit_idx: 0,
        pattern_rev: 1,
        run_internal: false,
        internal_ppq: 0.0,
        midi_clock_running: false,
        midi_clock_ppq: 0.0,
        midi_clock_bpm: 120.0,
        midi_clock_last_sample: 0,
        midi_clock_has_last: false,
    });
    Box::into_raw(state)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_free(eng: *mut HexenkesselWasm) {
    if eng.is_null() {
        return;
    }
    unsafe {
        let state = Box::from_raw(eng);
        hkw_free(state.hk);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_param_count(_eng: *const HexenkesselWasm) -> i32 {
    unsafe { hkw_nparam() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_set_param(eng: *mut HexenkesselWasm, p: i32, v: f32, user: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    if s.training && user != 0 {
        s.announce_param(p);
        return;
    }
    unsafe { hkw_set_param(s.hk, p, v.clamp(0.0, 1.0)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_get_param(eng: *const HexenkesselWasm, p: i32) -> f32 {
    if eng.is_null() {
        return 0.0;
    }
    let s = unsafe { &*eng };
    unsafe { hkw_get_param(s.hk, p) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_format_param(
    eng: *const HexenkesselWasm,
    p: i32,
    buf: *mut u8,
    cap: i32,
) -> i32 {
    if eng.is_null() || buf.is_null() || cap <= 0 {
        return 0;
    }
    let s = unsafe { &*eng };
    unsafe { hkw_format_param(s.hk, p, buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_touch_param(eng: *mut HexenkesselWasm, p: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    if s.training {
        s.announce_param(p);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_set_training(eng: *mut HexenkesselWasm, on: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    s.training = on != 0;
    s.queue_text(if s.training { b"Training Mode on" } else { b"Training Mode off" });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_shift(eng: *mut HexenkesselWasm, down: i32) {
    if eng.is_null() || down == 0 {
        return;
    }
    let s = unsafe { &mut *eng };
    let window = (s.sr * 0.45) as u64;
    if s.shift_last_sample > 0 && s.sample_clock.saturating_sub(s.shift_last_sample) <= window {
        s.shift_last_sample = 0;
        s.training = !s.training;
        s.queue_text(if s.training { b"Training Mode on" } else { b"Training Mode off" });
    } else {
        s.shift_last_sample = s.sample_clock.max(1);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_sysex(eng: *const HexenkesselWasm, _a: i32, _b: i32, _c: i32) -> i32 {
    if eng.is_null() {
        return -1;
    }
    let s = unsafe { &*eng };
    if s.pending_announce { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_announcement(eng: *mut HexenkesselWasm, buf: *mut u8, cap: i32) -> i32 {
    if eng.is_null() || buf.is_null() || cap <= 0 {
        return 0;
    }
    let s = unsafe { &mut *eng };
    s.pending_announce = false;
    let n = s.announce_len.min((cap - 1) as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(s.announce_buf.as_ptr(), buf, n);
        *buf.add(n) = 0;
    }
    n as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_trigger(
    eng: *mut HexenkesselWasm,
    inst: i32,
    vel: f32,
    accent: i32,
    user: i32,
) {
    if eng.is_null() || !(0..10).contains(&inst) {
        return;
    }
    let s = unsafe { &mut *eng };
    if s.training && user != 0 {
        let mut msg = Vec::with_capacity(64);
        msg.extend_from_slice(INST_NAMES[inst as usize]);
        msg.extend_from_slice(b" trigger (MIDI note ");
        let note = 36 + inst;
        msg.push(b'0' + (note / 10) as u8);
        msg.push(b'0' + (note % 10) as u8);
        msg.push(b')');
        s.queue_text(&msg);
        return;
    }
    unsafe { hkw_trigger(s.hk, inst, vel, accent) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_kit_count(_eng: *const HexenkesselWasm) -> i32 {
    unsafe { hkw_nkits() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_kit_name(
    _eng: *const HexenkesselWasm,
    idx: i32,
    buf: *mut u8,
    cap: i32,
) -> i32 {
    unsafe { hkw_kit_name(idx, buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_load_kit(eng: *mut HexenkesselWasm, idx: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    let count = unsafe { hkw_nkits() };
    if idx < 0 || idx >= count {
        return;
    }
    unsafe { hkw_load_kit(s.hk, idx) };
    s.kit_idx = idx as u8;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_pattern_count(_eng: *const HexenkesselWasm) -> i32 {
    unsafe { hkw_nfactory_patterns() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_pattern_name(
    eng: *const HexenkesselWasm,
    idx: i32,
    buf: *mut u8,
    cap: i32,
) -> i32 {
    if eng.is_null() {
        return 0;
    }
    let s = unsafe { &*eng };
    unsafe { hkw_pattern_name(s.hk, idx, buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_select_pattern(eng: *mut HexenkesselWasm, idx: i32, immediate: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { hkw_select_pattern(s.hk, idx, immediate) };
    if immediate != 0 {
        s.internal_ppq = 0.0;
    }
    s.pattern_rev = s.pattern_rev.wrapping_add(1);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_reload_pattern(eng: *mut HexenkesselWasm, idx: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { hkw_reload_pattern(s.hk, idx) };
    s.pattern_rev = s.pattern_rev.wrapping_add(1);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_clear_pattern(eng: *mut HexenkesselWasm, pat: i32, track: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { hkw_clear_pattern(s.hk, pat, track) };
    s.pattern_rev = s.pattern_rev.wrapping_add(1);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_set_run(eng: *mut HexenkesselWasm, on: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    if s.training {
        s.queue_text(b"Start / Stop: runs the built-in 10-track step sequencer");
        return;
    }
    let want = on != 0;
    if want && !s.run_internal {
        s.internal_ppq = 0.0;
    }
    s.run_internal = want;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_set_mute(eng: *mut HexenkesselWasm, mask: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { hkw_set_mute(s.hk, mask as u32) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_set_roll(eng: *mut HexenkesselWasm, mask: i32, beats: f32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { hkw_set_roll(s.hk, mask as u32, beats) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_step_get(
    eng: *const HexenkesselWasm,
    pat: i32,
    inst: i32,
    step: i32,
) -> u32 {
    if eng.is_null() {
        return 0;
    }
    let s = unsafe { &*eng };
    unsafe { hkw_step_get(s.hk, pat, inst, step) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_step_set(
    eng: *mut HexenkesselWasm,
    pat: i32,
    inst: i32,
    step: i32,
    f: i32,
    rep: i32,
    odds: i32,
    shift: i32,
) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { hkw_step_set(s.hk, pat, inst, step, f, rep, odds, shift) };
    s.pattern_rev = s.pattern_rev.wrapping_add(1);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_track_get(eng: *const HexenkesselWasm, pat: i32, inst: i32) -> u32 {
    if eng.is_null() {
        return 16;
    }
    let s = unsafe { &*eng };
    unsafe { hkw_track_get(s.hk, pat, inst) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_track_set(
    eng: *mut HexenkesselWasm,
    pat: i32,
    inst: i32,
    len: i32,
    scale: i32,
    dir: i32,
    shuffle: i32,
) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { hkw_track_set(s.hk, pat, inst, len, scale, dir, shuffle) };
    s.pattern_rev = s.pattern_rev.wrapping_add(1);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_set_master_len(eng: *mut HexenkesselWasm, pat: i32, len: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { hkw_master_len_set(s.hk, pat, len) };
    s.pattern_rev = s.pattern_rev.wrapping_add(1);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_set_gacc(eng: *mut HexenkesselWasm, pat: i32, step: i32, on: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    unsafe { hkw_gacc_set(s.hk, pat, step, on) };
    s.pattern_rev = s.pattern_rev.wrapping_add(1);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_pattern_snapshot(
    eng: *const HexenkesselWasm,
    pat: i32,
    out: *mut u8,
    cap: i32,
) -> i32 {
    if eng.is_null() || out.is_null() || cap <= 0 {
        return 0;
    }
    let s = unsafe { &*eng };
    unsafe { hkw_pattern_snapshot(s.hk, pat, out, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_button(eng: *mut HexenkesselWasm, btn: i32) {
    if eng.is_null() {
        return;
    }
    let s = unsafe { &mut *eng };
    if s.training {
        let msg: &[u8] = match btn {
            0 => b"Start / Stop: toggles the built-in 10-track sequencer",
            1 => b"Reset voices: silences all ringing drums and cymbals",
            _ => b"Panel button",
        };
        s.queue_text(msg);
        return;
    }
    match btn {
        0 => {
            s.run_internal = !s.run_internal;
            if s.run_internal {
                s.internal_ppq = 0.0;
            }
        }
        1 => {
            s.run_internal = false;
            s.midi_clock_running = false;
            unsafe {
                hkw_set_roll(s.hk, 0, 0.25);
                hkw_reset(s.hk);
            }
        }
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_process(
    eng: *mut HexenkesselWasm,
    out_l: *mut f32,
    out_r: *mut f32,
    frames: i32,
    midi_ptr: *const u8,
    midi_count: i32,
    _midi_out_ptr: *mut u8,
    _midi_out_cap: i32,
) -> i32 {
    if eng.is_null() || out_l.is_null() || out_r.is_null() || frames <= 0 {
        return 0;
    }
    let s = unsafe { &mut *eng };

    if !midi_ptr.is_null() && midi_count > 0 {
        for i in 0..midi_count as usize {
            let base = unsafe { midi_ptr.add(i * 8) };
            let ev_frame = unsafe {
                i32::from_le_bytes([*base, *base.add(1), *base.add(2), *base.add(3)])
            }
            .max(0) as u64;
            let len = unsafe { *base.add(4) };
            if len == 0 {
                continue;
            }
            let b0 = unsafe { *base.add(5) };
            let b1 = unsafe { *base.add(6) };
            let b2 = unsafe { *base.add(7) };
            match b0 {
                0xFA => {
                    s.midi_clock_running = true;
                    s.midi_clock_ppq = 0.0;
                    s.midi_clock_has_last = false;
                }
                0xFC => {
                    s.midi_clock_running = false;
                    s.midi_clock_has_last = false;
                }
                0xF8 => {
                    let at = s.sample_clock + ev_frame;
                    if s.midi_clock_has_last && at > s.midi_clock_last_sample {
                        let dt = (at - s.midi_clock_last_sample) as f64 / (s.sr as f64);
                        if dt > 0.001 && dt < 1.0 {
                            let est = 60.0 / (dt * 24.0);
                            if (20.0..=320.0).contains(&est) {
                                s.midi_clock_bpm = s.midi_clock_bpm * 0.8 + est * 0.2;
                            }
                        }
                    }
                    s.midi_clock_last_sample = at;
                    s.midi_clock_has_last = true;
                    if s.midi_clock_running {
                        s.midi_clock_ppq += 1.0 / 24.0;
                    }
                }
                _ => {
                    let status = b0 & 0xF0;
                    match status {
                        0x90 if b2 > 0 => {
                            // Panel map: MIDI notes 36..45 -> voices 0..9. Velocity >= 100 triggers accent.
                            if (36..=45).contains(&b1) {
                                let inst = (b1 - 36) as i32;
                                let vel = (b2 as f32) / 127.0;
                                let acc = if b2 >= 100 { 1 } else { 0 };
                                unsafe { hkw_trigger(s.hk, inst, vel, acc) };
                            }
                        }
                        0xB0 if b1 == 120 || b1 == 123 => {
                            s.run_internal = false;
                            s.midi_clock_running = false;
                            unsafe {
                                hkw_set_roll(s.hk, 0, 0.25);
                                hkw_reset(s.hk);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    let internal_bpm = unsafe { hkw_tempo_bpm(s.hk) } as f64;
    let (playing, ppq, bpm) = if s.midi_clock_running {
        (1, s.midi_clock_ppq, s.midi_clock_bpm)
    } else if s.run_internal {
        let p = s.internal_ppq;
        s.internal_ppq += (frames as f64) * (internal_bpm / 60.0 / (s.sr as f64));
        (1, p, internal_bpm)
    } else {
        (0, 0.0, internal_bpm)
    };

    unsafe { hkw_process(s.hk, out_l, out_r, frames, playing, ppq, bpm) };
    s.sample_clock = s.sample_clock.wrapping_add(frames as u64);
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hexenkessel_status(eng: *const HexenkesselWasm, out: *mut u8) {
    if eng.is_null() || out.is_null() {
        return;
    }
    let s = unsafe { &*eng };
    let buf = unsafe { std::slice::from_raw_parts_mut(out, 80) };
    buf.fill(0);
    unsafe {
        let running = s.run_internal || s.midi_clock_running;
        let sel_pat = hkw_selected_pattern(s.hk);
        let act_pat = if running { hkw_active_pattern(s.hk) } else { sel_pat };
        buf[0] = if running { 1 } else { 0 };
        buf[1] = act_pat.clamp(0, 255) as u8;
        buf[2] = s.kit_idx;
        buf[3] = if s.training { 1 } else { 0 };
        let mnow = hkw_master_now(s.hk);
        buf[4] = if mnow < 0 { 255 } else { mnow.min(254) as u8 };
        buf[5] = hkw_master_len_get(s.hk, act_pat).clamp(1, 64) as u8;
        for i in 0..10 {
            let st = hkw_step_now(s.hk, i as i32);
            buf[6 + i] = if st < 0 { 255 } else { st.min(254) as u8 };
        }
        let mute = (hkw_get_mute(s.hk) & 0x3FF) as u16;
        let roll = (hkw_get_roll(s.hk) & 0x3FF) as u16;
        buf[16..18].copy_from_slice(&mute.to_le_bytes());
        buf[18..20].copy_from_slice(&roll.to_le_bytes());
        buf[20..24].copy_from_slice(&hkw_reduction_db(s.hk).to_le_bytes());
        let bpm = if s.midi_clock_running {
            s.midi_clock_bpm as f32
        } else {
            hkw_tempo_bpm(s.hk)
        };
        buf[24..28].copy_from_slice(&bpm.to_le_bytes());
        for i in 0..10 {
            let m = hkw_meter(s.hk, i as i32);
            buf[28 + i * 4..32 + i * 4].copy_from_slice(&m.to_le_bytes());
        }
        buf[68..72].copy_from_slice(&s.pattern_rev.to_le_bytes());
        buf[72] = sel_pat.clamp(0, 255) as u8;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn web_alloc(len: usize) -> *mut u8 {
    let mut buf = vec![0u8; len.max(1)].into_boxed_slice();
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn web_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len.max(1))) });
    }
}
