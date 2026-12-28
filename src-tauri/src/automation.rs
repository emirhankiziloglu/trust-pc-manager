//! Runs the game booster and the battery profile on one thread of their own. The thread sleeps until a window comes
//! to the front, the UI asks something, or, while a game runs, a second has passed.

use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};
use trust_core::booster::{self, Engine};
use trust_core::gaming::{self, Profile};
use trust_core::settings::Settings;
use trust_core::{Error, Result, ops, power};

use crate::State;

type Work = Box<dyn FnOnce(&mut Engine, &Settings) + Send>;

enum Message {
    Front(u32),
    Work(Work),
}

static QUEUE: OnceLock<Sender<Message>> = OnceLock::new();

/// How long live numbers go on after the UI last asked for them.
const WATCHED: Duration = Duration::from_secs(4);
const BATTERY: Duration = Duration::from_secs(15);

fn settings(app: &AppHandle) -> Settings {
    app.state::<State>().settings.lock().unwrap().clone()
}

/// Runs `f` on the booster's thread and waits for the answer.
pub fn with<T: Send + 'static>(
    wait: Duration,
    f: impl FnOnce(&mut Engine, &Settings) -> T + Send + 'static,
) -> Result<T> {
    let gone = || Error::Command("booster".into());
    let (send, answer) = channel();
    let work: Work = Box::new(move |e, s| drop(send.send(f(e, s))));
    QUEUE
        .get()
        .ok_or_else(gone)?
        .send(Message::Work(work))
        .map_err(|_| gone())?;
    answer.recv_timeout(wait).map_err(|_| gone())
}

pub fn start(app: AppHandle) {
    let (send, receive) = channel();
    if QUEUE.set(send.clone()).is_err() {
        return;
    }
    std::thread::spawn(move || run(&app, &receive));
    std::thread::spawn(move || {
        booster::watch_foreground(move |pid| drop(send.send(Message::Front(pid))))
    });
}

fn run(app: &AppHandle, receive: &Receiver<Message>) {
    let mut e = Engine::default();
    let mut s = settings(app);
    e.look_around(&s);
    let (mut next, mut battery) = (Instant::now(), Instant::now());
    let mut asked: Option<Instant> = None;
    loop {
        e.watched = asked.is_some_and(|a| a.elapsed() < WATCHED);
        // Also after the battery profile was switched off, to end what it started.
        let on_battery = s.automation.battery_saver
            || gaming::active().is_some_and(|a| a.automatic && a.profile == Profile::Battery);
        let wake = [e.busy().then_some(next), on_battery.then_some(battery)]
            .into_iter()
            .flatten()
            .min();
        let message = match wake {
            Some(t) => receive.recv_timeout(t.saturating_duration_since(Instant::now())),
            None => receive.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        s = settings(app);
        let mut changed = false;
        match message {
            Ok(Message::Front(pid)) => changed = e.foreground(pid, &s),
            Ok(Message::Work(f)) => {
                f(&mut e, &s);
                if std::mem::take(&mut e.watched) {
                    asked = Some(Instant::now());
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if e.busy() && Instant::now() >= next {
            changed |= e.tick(&s);
            next = Instant::now() + Duration::from_secs(1);
        } else if !e.busy() && e.live().reading.is_some() {
            // Nobody watches and nothing runs any more: gives sensors and events back.
            e.tick(&s);
        }
        if on_battery && Instant::now() >= battery {
            battery = Instant::now() + BATTERY;
            if let Some(p) = gaming::decide(
                &s.automation,
                power::on_battery(),
                gaming::active().as_ref(),
            ) {
                let _ = ops::set_profile(p, &s, true);
                changed = true;
            }
        }
        if changed {
            let _ = app.emit("profile", ());
        }
    }
}

/// Settings or the profile changed outside the booster's thread.
pub fn refresh() {
    let _ = with(Duration::from_secs(20), |e, s| {
        let game = gaming::active().is_some_and(|a| a.automatic && a.profile == Profile::Gaming);
        if game && !s.automation.game_detect {
            let _ = ops::set_profile(Profile::Balanced, s, true);
        }
        e.refresh();
        e.look_around(s);
    });
}

/// The app closes: sessions are kept and nothing that would need the app stays changed.
pub fn quit() {
    let _ = with(Duration::from_secs(5), |e, s| e.quit(s));
    let _ = gaming::app_ended();
}
