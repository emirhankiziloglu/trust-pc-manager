//! Load, clocks and temperatures around a game. A number this PC does not give stays empty.
//!
//! The temperature of the processor is missing on purpose: reading it needs a kernel driver, and a driver is a
//! bigger risk than a missing number.

use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::{HMODULE, LUID};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Performance::PDH_HCOUNTER;
use windows::core::{PCSTR, s, w};

use crate::monitor::{Adapter, Pdh, adapters, cpu_load, cpu_times, gpu_usage};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    Heat,
    Power,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reading {
    /// Percent of the whole processor, and of its busiest logical core.
    pub cpu: Option<f32>,
    pub cpu_core: Option<f32>,
    pub cpu_mhz: Option<u32>,
    /// The firmware holds the processor back, for heat or power.
    pub cpu_held_back: Option<bool>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub gpu: Option<f32>,
    pub gpu_name: String,
    pub gpu_temp: Option<f32>,
    pub gpu_mhz: Option<u32>,
    /// Percent of the power the card may draw.
    pub gpu_power: Option<f32>,
    pub gpu_limit: Option<Limit>,
    pub vram_used: Option<u64>,
    pub vram_total: u64,
    pub vram_game: Option<u64>,
}

struct Card {
    adapter: Adapter,
    handle: Option<u32>,
}

pub struct Sensors {
    pdh: Option<Pdh>,
    engines: Option<PDH_HCOUNTER>,
    vram: Option<PDH_HCOUNTER>,
    vram_process: Option<PDH_HCOUNTER>,
    cores: Option<PDH_HCOUNTER>,
    speed: Option<PDH_HCOUNTER>,
    base_mhz: Option<PDH_HCOUNTER>,
    limit: Option<PDH_HCOUNTER>,
    cards: Vec<Card>,
    nvml: Option<Nvml>,
    cpu: Option<(u64, u64)>,
}

// Handles of counters and cards; only used behind `&mut self`.
unsafe impl Send for Sensors {}

fn luid(text: &str) -> Option<LUID> {
    let mut p = text.strip_prefix("luid_0x")?.split("_0x");
    let hex = |s: Option<&str>| u32::from_str_radix(s?, 16).ok();
    let (high, low) = (hex(p.next())?, hex(p.next())?);
    Some(LUID {
        HighPart: high as i32,
        LowPart: low,
    })
}

impl Default for Sensors {
    fn default() -> Self {
        let pdh = Pdh::new();
        let add = |p| pdh.as_ref().and_then(|q| q.add(p));
        let cards: Vec<Card> = adapters()
            .into_iter()
            .map(|adapter| {
                let handle = luid(&adapter.luid).and_then(|l| {
                    let mut o = D3DKMT_OPENADAPTERFROMLUID {
                        AdapterLuid: l,
                        hAdapter: 0,
                    };
                    unsafe { D3DKMTOpenAdapterFromLuid(&mut o) }
                        .is_ok()
                        .then_some(o.hAdapter)
                });
                Card { adapter, handle }
            })
            .collect();
        let nvidia = cards
            .iter()
            .any(|c| c.adapter.name.to_lowercase().contains("nvidia"));
        let me = Self {
            engines: add(r"\GPU Engine(*)\Utilization Percentage"),
            vram: add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            vram_process: add(r"\GPU Process Memory(*)\Dedicated Usage"),
            cores: add(r"\Processor Information(*)\% Processor Time"),
            speed: add(r"\Processor Information(_Total)\% Processor Performance"),
            base_mhz: add(r"\Processor Information(_Total)\Processor Frequency"),
            limit: add(r"\Processor Information(_Total)\% Performance Limit"),
            cpu: cpu_times(),
            nvml: if nvidia { Nvml::open() } else { None },
            cards,
            pdh,
        };
        if let Some(p) = &me.pdh {
            p.collect();
        }
        me
    }
}

impl Drop for Sensors {
    fn drop(&mut self) {
        for h in self.cards.iter().filter_map(|c| c.handle) {
            let _ = unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: h }) };
        }
    }
}

fn ask<T>(handle: u32, kind: KMTQUERYADAPTERINFOTYPE, data: &mut T) -> bool {
    let mut q = D3DKMT_QUERYADAPTERINFO {
        hAdapter: handle,
        Type: kind,
        pPrivateDriverData: data as *mut T as _,
        PrivateDriverDataSize: size_of::<T>() as u32,
    };
    unsafe { D3DKMTQueryAdapterInfo(&mut q) }.is_ok()
}

impl Sensors {
    /// `game`: processes whose graphics memory counts as the game's. Their card is the one that is shown.
    pub fn read(&mut self, game: &[u32]) -> Reading {
        let times = cpu_times();
        let cpu = self
            .cpu
            .zip(times)
            .and_then(|(a, b)| cpu_load(a, b))
            .map(|v| v as f32);
        self.cpu = times;
        let (mem_used, mem_total) = crate::util::memory_status();
        let mut r = Reading {
            cpu,
            mem_used,
            mem_total,
            ..Default::default()
        };
        let Some(p) = self.pdh.as_ref().filter(|p| p.collect()) else {
            return r;
        };
        r.cpu_core = p
            .many(self.cores)
            .iter()
            .filter(|(n, _)| !n.contains("_Total"))
            .map(|(_, v)| *v as f32)
            .reduce(f32::max)
            .map(|v| v.min(100.0));
        r.cpu_mhz = p
            .one(self.base_mhz)
            .zip(p.one(self.speed))
            .map(|(mhz, percent)| (mhz * percent / 100.0) as u32)
            .filter(|m| *m > 0);
        r.cpu_held_back = p.one(self.limit).map(|v| v > 0.0 && v < 99.5);
        let (engines, vram, own) = (
            p.many(self.engines),
            p.many(self.vram),
            p.many(self.vram_process),
        );
        let of_game = |name: &str| {
            name.strip_prefix("pid_")
                .and_then(|n| n.split('_').next()?.parse().ok())
                .is_some_and(|pid| game.contains(&pid))
        };
        let game_load = |c: &Card| {
            engines
                .iter()
                .filter(|(n, _)| of_game(n) && n.to_lowercase().contains(&c.adapter.luid))
                .map(|(_, v)| v)
                .sum::<f64>()
        };
        let Some(card) = self.cards.iter().max_by(|a, b| {
            game_load(a)
                .total_cmp(&game_load(b))
                .then(a.adapter.vram.cmp(&b.adapter.vram))
        }) else {
            return r;
        };
        let here = |n: &str| n.to_lowercase().contains(&card.adapter.luid);
        r.gpu_name = card.adapter.name.clone();
        r.vram_total = card.adapter.vram;
        r.gpu = gpu_usage(&engines, &card.adapter.luid).map(|v| v as f32);
        r.vram_used = vram.iter().find(|(n, _)| here(n)).map(|(_, v)| *v as u64);
        r.vram_game = own
            .iter()
            .filter(|(n, _)| of_game(n) && here(n))
            .map(|(_, v)| *v as u64)
            .reduce(|a, b| a + b);
        if let Some(h) = card.handle {
            let mut a = D3DKMT_ADAPTER_PERFDATA::default();
            if ask(h, KMTQAITYPE_ADAPTERPERFDATA, &mut a) {
                // Tenths of a degree, tenths of a percent. Zero means the driver does not tell.
                r.gpu_temp = Some(a.Temperature as f32 / 10.0).filter(|t| (1.0..150.0).contains(t));
                r.gpu_power = Some(a.Power as f32 / 10.0).filter(|v| *v > 0.0);
            }
            let mut n = D3DKMT_NODE_PERFDATA::default();
            if ask(h, KMTQAITYPE_NODEPERFDATA, &mut n) {
                r.gpu_mhz = Some((n.Frequency / 1_000_000) as u32).filter(|m| *m > 0);
            }
        }
        if card.adapter.name.to_lowercase().contains("nvidia")
            && let Some(n) = &self.nvml
        {
            r.gpu_limit = n.limit();
            r.gpu_mhz = n.clock().or(r.gpu_mhz);
        }
        r
    }
}

/// NVIDIA's own library, part of its driver. Used only to learn why the card runs below its clock.
struct Nvml {
    lib: HMODULE,
    device: *mut c_void,
}

type Dev = *mut c_void;
impl Nvml {
    fn get<F: Copy>(lib: HMODULE, name: PCSTR) -> Option<F> {
        const { assert!(size_of::<F>() == size_of::<usize>()) };
        unsafe { GetProcAddress(lib, name).map(|f| std::mem::transmute_copy(&f)) }
    }

    fn open() -> Option<Self> {
        unsafe {
            let lib = LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let init: extern "C" fn() -> i32 = Self::get(lib, s!("nvmlInit_v2"))?;
            let first: extern "C" fn(u32, *mut Dev) -> i32 =
                Self::get(lib, s!("nvmlDeviceGetHandleByIndex_v2"))?;
            let mut device = std::ptr::null_mut();
            (init() == 0 && first(0, &mut device) == 0).then_some(Self { lib, device })
        }
    }

    fn limit(&self) -> Option<Limit> {
        let f: extern "C" fn(Dev, *mut u64) -> i32 =
            Self::get(self.lib, s!("nvmlDeviceGetCurrentClocksThrottleReasons"))?;
        let mut why = 0;
        if f(self.device, &mut why) != 0 {
            return None;
        }
        reason(why)
    }

    fn clock(&self) -> Option<u32> {
        let f: extern "C" fn(Dev, i32, *mut u32) -> i32 =
            Self::get(self.lib, s!("nvmlDeviceGetClockInfo"))?;
        let mut mhz = 0;
        (f(self.device, 0, &mut mhz) == 0).then_some(mhz)
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        if let Some(f) = Self::get::<extern "C" fn() -> i32>(self.lib, s!("nvmlShutdown")) {
            f();
        }
    }
}

/// Bits as in nvml.h: software and hardware thermal slowdown, then power cap and power brake.
fn reason(bits: u64) -> Option<Limit> {
    if bits & (0x20 | 0x40) != 0 {
        Some(Limit::Heat)
    } else if bits & (0x4 | 0x80) != 0 {
        Some(Limit::Power)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_cards() {
        assert_eq!(
            luid("luid_0x00000001_0x0000abcd").map(|l| (l.HighPart, l.LowPart)),
            Some((1, 0xabcd))
        );
        assert!(luid("nonsense").is_none());
        assert_eq!(
            (reason(0x1), reason(0x4), reason(0x24)),
            (None, Some(Limit::Power), Some(Limit::Heat))
        );
    }

    #[test]
    fn a_real_reading_is_plausible() {
        let mut s = Sensors::default();
        std::thread::sleep(std::time::Duration::from_millis(400));
        let r = s.read(&[]);
        eprintln!("{r:?}");
        assert!(r.mem_used > 0 && r.mem_used < r.mem_total);
        assert!(
            r.cpu.is_none_or(|v| (0.0..=100.0).contains(&v))
                && r.gpu.is_none_or(|v| (0.0..=100.0).contains(&v))
        );
        assert!(
            r.cpu_mhz.is_none_or(|m| (200..8000).contains(&m)),
            "{:?}",
            r.cpu_mhz
        );
    }
}
