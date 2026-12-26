//! Read-only look at this PC: `cargo run -p trust-core --example probe`. Changes nothing.
use trust_core::{Ctx, apps, icons, monitor, safety::Guard, scan, services, startup};
use std::time::Instant;

fn main() {
    let t = Instant::now();
    let r = scan::run(&Guard::new(&[]), &Ctx::quiet()).unwrap();
    println!("smart scan {:?}, score {}", t.elapsed(), r.score);
    for f in &r.findings {
        println!("  {:16} {:?} count={} MB={} points={}", f.id, f.severity, f.count, f.bytes >> 20, f.points);
    }
    for j in r.junk.reports.iter().filter(|j| j.files > 0 || j.blocked_by.is_some() || j.denied) {
        println!("  rule {:22} files={:6} MB={:6} blocked={:?} denied={}", j.id, j.files, j.bytes >> 20, j.blocked_by, j.denied);
    }
    for p in &r.privacy {
        println!("  tweak {:24} applied={} available={} admin={}", p.id, p.applied, p.available, p.admin);
    }
    println!("updates {:?}", r.updates.map(|u| u.len()));
    let mut m = monitor::Monitor::default();
    std::thread::sleep(std::time::Duration::from_secs(1));
    let s = m.sample();
    println!("cpu {} {:.1?}% ram {}/{} MB disk {:?} net {:.0}", s.cpu_name, s.cpu, s.mem_used >> 20, s.mem_total >> 20, s.disk_active, s.net_down);
    s.gpus.iter().for_each(|g| println!("gpu {g:?}"));
    s.volumes.iter().for_each(|v| println!("vol {} {} free {} GB", v.mount, v.kind, v.free >> 30));
    let st = startup::list();
    println!("startup {} (on {}, missing {})", st.len(), st.iter().filter(|s| s.enabled).count(), st.iter().filter(|s| s.missing).count());
    let t = Instant::now();
    println!("services {} in {:?}", services::list().unwrap().len(), t.elapsed());
    let t = Instant::now();
    let a = apps::list();
    println!("apps {} (store {}) in {:?}", a.len(), a.iter().filter(|a| a.store).count(), t.elapsed());
    let t = Instant::now();
    let i = icons::for_apps(&a.iter().map(|a| a.id.clone()).collect::<Vec<_>>());
    println!("icons {} ({} KB) in {:?}", i.len(), i.values().map(String::len).sum::<usize>() >> 10, t.elapsed());
    a.iter().filter(|a| !i.contains_key(&a.id)).for_each(|a| println!("  no icon: {} [{}]", a.name, a.id));
}
