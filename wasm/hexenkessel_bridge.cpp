/* SPDX-License-Identifier: MPL-2.0
 * Copyright (C) 2026 swtdr34mz (HEXENKESSEL), Tom Dread (WASM bridge)
 * C ABI bridge for HEXENKESSEL's C++ DSP engine, for wasm32-unknown-unknown builds. */
#include "Engine.h"
#include "Kits.h"
#include "Presets.h"
#include "Params.h"
#include <cstdio>
#include <cstring>
#include <stdlib.h>

#ifdef __wasm__
void *operator new(size_t size) { return ::malloc(size ? size : 1); }
void *operator new[](size_t size) { return ::malloc(size ? size : 1); }
void operator delete(void *ptr) noexcept { ::free(ptr); }
void operator delete[](void *ptr) noexcept { ::free(ptr); }
void operator delete(void *ptr, size_t) noexcept { ::free(ptr); }
void operator delete[](void *ptr, size_t) noexcept { ::free(ptr); }

extern "C" int __cxa_atexit(void (*)(void *), void *, void *) { return 0; }
#endif

struct HkWrap {
    hk::Engine eng;
    hk::Pattern factory[16];
};

extern "C" {

HkWrap *hkw_new(float sample_rate)
{
    HkWrap *w = new HkWrap();
    w->eng.prepare(sample_rate);
    hk::loadFactoryPatterns(w->eng.patterns);
    for (int i = 0; i < 16; ++i)
        w->factory[i] = w->eng.patterns[i];
    return w;
}

void hkw_free(HkWrap *w)
{
    delete w;
}

void hkw_reset(HkWrap *w)
{
    if (w) w->eng.reset();
}

int hkw_nparam(void) { return hk::NPARAM; }
int hkw_ninst(void) { return hk::NINST; }
int hkw_nkits(void) { return hk::NKITS; }
int hkw_nfactory_patterns(void) { return 16; }

void hkw_set_param(HkWrap *w, int p, float v)
{
    if (!w || p < 0 || p >= hk::NPARAM) return;
    if (v < 0.0f) v = 0.0f;
    if (v > 1.0f) v = 1.0f;
    w->eng.setParam(p, v);
}

float hkw_get_param(const HkWrap *w, int p)
{
    if (!w || p < 0 || p >= hk::NPARAM) return 0.0f;
    return w->eng.param(p);
}

int hkw_format_param(const HkWrap *w, int p, char *out, int cap)
{
    if (!w || p < 0 || p >= hk::NPARAM || !out || cap <= 0) return 0;
    char val[64];
    hk::paramText(p, w->eng.param(p), val, (int)sizeof(val));
    int n = std::snprintf(out, (size_t)cap, "%s: %s", hk::PARAMS[p].name, val);
    return n < 0 ? 0 : (n >= cap ? cap - 1 : n);
}

int hkw_kit_name(int idx, char *out, int cap)
{
    if (idx < 0 || idx >= hk::NKITS || !out || cap <= 0) return 0;
    int n = std::snprintf(out, (size_t)cap, "%s", hk::KITS[idx].name);
    return n < 0 ? 0 : (n >= cap ? cap - 1 : n);
}

void hkw_load_kit(HkWrap *w, int idx)
{
    if (!w || idx < 0 || idx >= hk::NKITS) return;
    float vals[hk::NKITPARAM];
    hk::kitValues(idx, vals);
    for (int p = 0; p < hk::NKITPARAM; ++p)
        w->eng.setParam(p, vals[p]);
}

int hkw_pattern_name(const HkWrap *w, int idx, char *out, int cap)
{
    if (!w || idx < 0 || idx >= hk::NPATTERN || !out || cap <= 0) return 0;
    int bank = idx / 16 + 1;
    int slot = idx % 16 + 1;
    const char *name = w->eng.patterns[idx].name;
    int n = (name && name[0])
        ? std::snprintf(out, (size_t)cap, "%d-%02d %s", bank, slot, name)
        : std::snprintf(out, (size_t)cap, "%d-%02d", bank, slot);
    return n < 0 ? 0 : (n >= cap ? cap - 1 : n);
}

void hkw_select_pattern(HkWrap *w, int idx, int immediate)
{
    if (!w || idx < 0 || idx >= hk::NPATTERN) return;
    w->eng.setParam(hk::P_PATTERN, hk::valueOf(hk::P_PATTERN, idx));
    if (immediate) {
        hk::Transport stop;
        stop.playing = false;
        stop.bpm = hk::bpmOf(w->eng.param(hk::P_TEMPO));
        w->eng.process(nullptr, nullptr, 0, stop);
    }
}

void hkw_reload_pattern(HkWrap *w, int idx)
{
    if (!w || idx < 0 || idx >= hk::NPATTERN) return;
    if (idx < 16)
        w->eng.patterns[idx] = w->factory[idx];
    else
        w->eng.patterns[idx].clear();
}

void hkw_trigger(HkWrap *w, int inst, float vel, int accent)
{
    if (!w || inst < 0 || inst >= hk::NINST) return;
    hk::Hit h;
    h.vel = vel < 0.0f ? 0.0f : (vel > 1.0f ? 1.0f : vel);
    h.accent = accent != 0;
    w->eng.play(inst, h);
}

void hkw_process(HkWrap *w, float *l, float *r, int n, int playing, double ppq, double bpm)
{
    if (!w) return;
    hk::Transport t;
    t.playing = playing != 0;
    t.ppq = ppq;
    t.bpm = bpm;
    w->eng.process(l, r, n, t);
}

int hkw_active_pattern(const HkWrap *w) { return w ? w->eng.activePattern() : 0; }
int hkw_selected_pattern(const HkWrap *w) { return w ? hk::stepOf(hk::P_PATTERN, w->eng.param(hk::P_PATTERN)) : 0; }
int hkw_step_now(const HkWrap *w, int inst)
{
    if (!w || inst < 0 || inst >= hk::NINST) return -1;
    return w->eng.stepNow[inst].load();
}
int hkw_master_now(const HkWrap *w) { return w ? w->eng.masterNow.load() : -1; }
float hkw_meter(const HkWrap *w, int inst)
{
    if (!w || inst < 0 || inst >= hk::NINST) return 0.0f;
    return w->eng.meter[inst].load();
}
float hkw_reduction_db(const HkWrap *w) { return w ? w->eng.reduction.load() : 0.0f; }
float hkw_tempo_bpm(const HkWrap *w) { return w ? hk::bpmOf(w->eng.param(hk::P_TEMPO)) : 120.0f; }

void hkw_set_mute(HkWrap *w, uint32_t mask) { if (w) w->eng.live.mute = mask & 0x3FFu; }
uint32_t hkw_get_mute(const HkWrap *w) { return w ? w->eng.live.mute : 0u; }

void hkw_set_roll(HkWrap *w, uint32_t mask, float beats)
{
    if (!w) return;
    w->eng.live.roll = mask & 0x3FFu;
    if (beats > 0.01f) w->eng.live.rollBeats = beats;
}
uint32_t hkw_get_roll(const HkWrap *w) { return w ? w->eng.live.roll : 0u; }

uint32_t hkw_step_get(const HkWrap *w, int pat, int inst, int step)
{
    if (!w || pat < 0 || pat >= hk::NPATTERN || inst < 0 || inst >= hk::NINST || step < 0 || step >= hk::MAXSTEP)
        return 0;
    const hk::Step &st = w->eng.patterns[pat].s[inst][step];
    return (uint32_t)st.f
        | ((uint32_t)st.rep << 8)
        | ((uint32_t)st.odds << 16)
        | ((uint32_t)(uint8_t)st.shift << 24);
}

void hkw_step_set(HkWrap *w, int pat, int inst, int step, int f, int rep, int odds, int shift)
{
    if (!w || pat < 0 || pat >= hk::NPATTERN || inst < 0 || inst >= hk::NINST || step < 0 || step >= hk::MAXSTEP)
        return;
    hk::Step &st = w->eng.patterns[pat].s[inst][step];
    st.f = (uint8_t)(f & 3);
    st.rep = (uint8_t)(rep < 1 ? 1 : (rep > 8 ? 8 : rep));
    st.odds = (uint8_t)(odds < 0 ? 0 : (odds >= hk::NODDS ? hk::NODDS - 1 : odds));
    st.shift = (int8_t)(shift < -50 ? -50 : (shift > 50 ? 50 : shift));
}

uint32_t hkw_track_get(const HkWrap *w, int pat, int inst)
{
    if (!w || pat < 0 || pat >= hk::NPATTERN || inst < 0 || inst >= hk::NINST)
        return 16u;
    const hk::Track &tk = w->eng.patterns[pat].t[inst];
    return (uint32_t)tk.len
        | ((uint32_t)tk.scale << 8)
        | ((uint32_t)tk.dir << 16)
        | ((uint32_t)tk.shuffle << 24);
}

void hkw_track_set(HkWrap *w, int pat, int inst, int len, int scale, int dir, int shuffle)
{
    if (!w || pat < 0 || pat >= hk::NPATTERN || inst < 0 || inst >= hk::NINST)
        return;
    hk::Track &tk = w->eng.patterns[pat].t[inst];
    tk.len = (uint8_t)(len < 1 ? 1 : (len > hk::MAXSTEP ? hk::MAXSTEP : len));
    tk.scale = (uint8_t)(scale < 0 ? 0 : (scale >= hk::NSCALE ? hk::NSCALE - 1 : scale));
    tk.dir = (uint8_t)(dir < 0 ? 0 : (dir >= hk::NDIR ? hk::NDIR - 1 : dir));
    tk.shuffle = (uint8_t)(shuffle < 0 ? 0 : (shuffle > 7 ? 7 : shuffle));
}

int hkw_master_len_get(const HkWrap *w, int pat)
{
    if (!w || pat < 0 || pat >= hk::NPATTERN) return 16;
    return w->eng.patterns[pat].master;
}

void hkw_master_len_set(HkWrap *w, int pat, int len)
{
    if (!w || pat < 0 || pat >= hk::NPATTERN) return;
    w->eng.patterns[pat].master = (uint8_t)(len < 1 ? 1 : (len > hk::MAXSTEP ? hk::MAXSTEP : len));
}

void hkw_gacc_set(HkWrap *w, int pat, int step, int on)
{
    if (!w || pat < 0 || pat >= hk::NPATTERN || step < 0 || step >= hk::MAXSTEP) return;
    w->eng.patterns[pat].gacc[step] = on != 0;
}

void hkw_clear_pattern(HkWrap *w, int pat, int track)
{
    if (!w || pat < 0 || pat >= hk::NPATTERN) return;
    if (track < 0) {
        char keep[20];
        std::memcpy(keep, w->eng.patterns[pat].name, sizeof(keep));
        w->eng.patterns[pat].clear();
        std::memcpy(w->eng.patterns[pat].name, keep, sizeof(keep));
    } else if (track < hk::NINST) {
        for (int s = 0; s < hk::MAXSTEP; ++s)
            w->eng.patterns[pat].s[track][s] = hk::Step();
    }
}

int hkw_pattern_snapshot(const HkWrap *w, int pat, uint8_t *out, int cap)
{
    constexpr int NEEDED = 1 + hk::NINST * 4 + hk::MAXSTEP + hk::NINST * hk::MAXSTEP * 4;
    if (!w || pat < 0 || pat >= hk::NPATTERN || !out || cap < NEEDED) return 0;
    const hk::Pattern &p = w->eng.patterns[pat];
    int o = 0;
    out[o++] = p.master;
    for (int i = 0; i < hk::NINST; ++i) {
        out[o++] = p.t[i].len;
        out[o++] = p.t[i].scale;
        out[o++] = p.t[i].dir;
        out[o++] = p.t[i].shuffle;
    }
    for (int s = 0; s < hk::MAXSTEP; ++s)
        out[o++] = p.gacc[s] ? 1 : 0;
    for (int i = 0; i < hk::NINST; ++i) {
        for (int s = 0; s < hk::MAXSTEP; ++s) {
            const hk::Step &st = p.s[i][s];
            out[o++] = st.f;
            out[o++] = st.rep;
            out[o++] = st.odds;
            out[o++] = (uint8_t)st.shift;
        }
    }
    return o;
}

} // extern "C"
