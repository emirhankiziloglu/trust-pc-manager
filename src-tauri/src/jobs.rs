use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use trust_core::util::Progress;
use trust_core::{Ctx, Error, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::State;

#[derive(Default)]
pub struct Jobs(Mutex<HashMap<String, Arc<AtomicBool>>>);

impl Jobs {
    pub fn cancel(&self, name: &str) {
        if let Some(flag) = self.0.lock().unwrap().get(name) {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

#[derive(Clone, Serialize)]
struct Event {
    job: String,
    #[serde(flatten)]
    progress: Progress,
}

/// Runs blocking work off the UI thread. One job per name; progress goes out at most 12 times a second.
pub async fn run<T: Send + 'static>(
    app: AppHandle,
    name: &str,
    work: impl FnOnce(&AppHandle, &Ctx) -> Result<T> + Send + 'static,
) -> Result<T> {
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let state = app.state::<State>();
        let mut jobs = state.jobs.0.lock().unwrap();
        if jobs.contains_key(name) {
            return Err(Error::Invalid(format!("{name} is already running")));
        }
        jobs.insert(name.into(), cancel.clone());
    }
    let (sender, job) = (app.clone(), name.to_string());
    let last = Mutex::new(Instant::now() - Duration::from_secs(1));
    let ctx = Ctx::new(cancel, move |progress| {
        let mut last = last.lock().unwrap();
        if last.elapsed() >= Duration::from_millis(80) || progress.percent == Some(100.0) {
            *last = Instant::now();
            let _ = sender.emit("progress", Event { job: job.clone(), progress });
        }
    });
    let inner = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || work(&inner, &ctx)).await;
    app.state::<State>().jobs.0.lock().unwrap().remove(name);
    result.unwrap_or_else(|e| Err(Error::Command(format!("internal error: {e}"))))
}
