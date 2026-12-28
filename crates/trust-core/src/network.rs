//! How good the connection is right now: round trip, its variation and lost packets. Only measures.

use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::*;

use crate::{Error, Result};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub sent: u32,
    pub lost: u32,
    /// Milliseconds. `None` when nothing came back.
    pub ping: Option<f32>,
    /// Average difference between one round trip and the next.
    pub jitter: Option<f32>,
    pub worst: Option<f32>,
}

/// One answer per packet; `None` for a lost one.
pub fn summary(times: &[Option<f32>]) -> Link {
    let got: Vec<f32> = times.iter().flatten().copied().collect();
    let mean = |v: &[f32]| (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32);
    let steps: Vec<f32> = got.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
    Link {
        sent: times.len() as u32,
        lost: (times.len() - got.len()) as u32,
        ping: mean(&got),
        jitter: mean(&steps),
        worst: got.iter().copied().reduce(f32::max),
    }
}

pub struct Pinger {
    handle: HANDLE,
    to: Ipv4Addr,
}

// The handle is only used behind `&self` calls that Windows allows from any thread.
unsafe impl Send for Pinger {}

impl Drop for Pinger {
    fn drop(&mut self) {
        let _ = unsafe { IcmpCloseHandle(self.handle) };
    }
}

impl Pinger {
    /// A name or an IPv4 address.
    pub fn new(host: &str) -> Result<Self> {
        let host = host.trim();
        if host.is_empty()
            || host.len() > 253
            || host.contains(|c: char| !(c.is_ascii_alphanumeric() || ".-".contains(c)))
        {
            return Err(Error::Invalid(host.into()));
        }
        let to = (host, 0u16)
            .to_socket_addrs()
            .map_err(|_| Error::NotFound(host.into()))?
            .find_map(|a| {
                if let SocketAddr::V4(v) = a {
                    Some(*v.ip())
                } else {
                    None
                }
            })
            .ok_or_else(|| Error::NotFound(host.into()))?;
        Self::to(to)
    }

    pub fn to(to: Ipv4Addr) -> Result<Self> {
        Ok(Self {
            handle: unsafe { IcmpCreateFile()? },
            to,
        })
    }

    /// Milliseconds, timed here: Windows' own answer only knows whole milliseconds.
    pub fn once(&self, timeout: u32) -> Option<f32> {
        let data = [0u8; 32];
        let mut reply = [0u64; 32];
        let start = std::time::Instant::now();
        let to = u32::from_ne_bytes(self.to.octets());
        let n = unsafe {
            IcmpSendEcho(
                self.handle,
                to,
                data.as_ptr() as _,
                data.len() as u16,
                None,
                reply.as_mut_ptr() as _,
                size_of_val(&reply) as u32,
                timeout,
            )
        };
        let took = start.elapsed().as_secs_f32() * 1000.0;
        let status = unsafe { (*(reply.as_ptr() as *const ICMP_ECHO_REPLY)).Status };
        (n > 0 && status == 0).then_some(took)
    }

    pub fn run(&self, count: u32, gap_ms: u64, mut each: impl FnMut(u32) -> bool) -> Link {
        let mut times = vec![];
        for i in 0..count {
            times.push(self.once(1000));
            if !each(i + 1) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(gap_ms));
        }
        summary(&times)
    }
}

/// The router: when this is slow too, the trouble is inside the house.
pub fn gateway() -> Option<Ipv4Addr> {
    let mut row = MIB_IPFORWARDROW::default();
    let anywhere = u32::from_ne_bytes([1, 1, 1, 1]);
    let hop = (unsafe { GetBestRoute(anywhere, None, &mut row) } == 0)
        .then(|| Ipv4Addr::from(row.dwForwardNextHop.to_ne_bytes()))?;
    (!hop.is_unspecified()).then_some(hop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_a_connection() {
        let l = summary(&[Some(10.0), Some(14.0), None, Some(12.0)]);
        assert_eq!((l.sent, l.lost), (4, 1));
        assert_eq!(
            (l.ping, l.jitter, l.worst),
            (Some(12.0), Some(3.0), Some(14.0))
        );
        assert_eq!(summary(&[None]).ping, None);
    }

    #[test]
    fn this_pc_answers_itself() {
        let l = Pinger::to(Ipv4Addr::LOCALHOST).unwrap().run(3, 1, |_| true);
        assert_eq!((l.sent, l.lost), (3, 0));
        assert!(l.ping.unwrap() < 100.0);
    }

    #[test]
    fn odd_hosts_are_refused() {
        assert!(
            Pinger::new("").is_err()
                && Pinger::new("a b").is_err()
                && Pinger::new("x;calc").is_err()
        );
    }
}
