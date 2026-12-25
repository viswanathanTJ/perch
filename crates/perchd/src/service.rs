use crate::backend::Backend;
use perch_proto::*;
use serde_json::to_string;
use std::future::{poll_fn, Future};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::time::Duration;
use zbus::{fdo, interface, object_server::SignalEmitter};

struct Monitor {
    backend: Arc<dyn Backend>,
    latest: Arc<Mutex<String>>,
    /// The config clients were last told about.
    announced: Arc<Mutex<Config>>,
}

fn json<T: serde::Serialize>(value: &T) -> fdo::Result<String> {
    to_string(value).map_err(|e| fdo::Error::Failed(e.to_string()))
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> fdo::Result<T> {
    serde_json::from_str(text).map_err(|e| fdo::Error::InvalidArgs(e.to_string()))
}

/// Runs `work` on its own thread. zbus answers every call on one executor thread,
/// so a scan done there would hold up all other calls.
fn offload<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = fdo::Result<T>> {
    let slot = Arc::new(Mutex::new((None, None::<Waker>)));
    let theirs = slot.clone();
    let spawned = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let out = work();
            let mut slot = theirs.lock().unwrap();
            slot.0 = Some(out);
            if let Some(waker) = slot.1.take() {
                waker.wake();
            }
        });
    async move {
        spawned.map_err(|e| fdo::Error::Failed(e.to_string()))?;
        Ok(poll_fn(move |cx| {
            let mut slot = slot.lock().unwrap();
            match slot.0.take() {
                Some(out) => Poll::Ready(out),
                None => {
                    slot.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await)
    }
}

impl Monitor {
    async fn slow<T: serde::Serialize>(
        &self,
        call: impl FnOnce(&dyn Backend) -> T + Send + 'static,
    ) -> fdo::Result<String> {
        let backend = self.backend.clone();
        offload(move || json(&call(&*backend))).await?
    }
}

#[interface(name = "org.perch.Monitor1")]
impl Monitor {
    fn get_totals(&self) -> String {
        self.latest.lock().unwrap().clone()
    }

    async fn get_apps(&self) -> fdo::Result<String> {
        self.slow(|b| b.apps()).await
    }

    /// `by` is a `TopBy`, such as `cpu`.
    async fn get_top_apps(&self, by: &str, rows: u32) -> fdo::Result<String> {
        let by: TopBy = parse(&json(&by)?)?;
        let rows = rows.clamp(1, 20) as usize;
        self.slow(move |b| TopApps::of(&b.apps(), by, rows)).await
    }

    async fn get_net_apps(&self) -> fdo::Result<String> {
        self.slow(|b| b.net_apps()).await
    }

    async fn get_hardware(&self) -> fdo::Result<String> {
        self.slow(|b| b.hardware()).await
    }

    /// `range` is a `Range`, such as `five-minutes`.
    async fn get_history(&self, range: &str) -> fdo::Result<String> {
        let range: Range = parse(&json(&range)?)?;
        let backend = self.backend.clone();
        offload(move || backend.history(range))
            .await?
            .map_err(|e| fdo::Error::Failed(e.to_string()))
    }

    /// Takes an `AwakeRequest`, or `null` to stop. `Totals::awake` shows the result.
    async fn set_awake(&self, request: &str) -> fdo::Result<()> {
        let request: Option<AwakeRequest> = parse(request)?;
        let backend = self.backend.clone();
        offload(move || backend.set_awake(request))
            .await?
            .map_err(fdo::Error::Failed)
    }

    async fn get_idle(&self) -> fdo::Result<String> {
        self.slow(|b| b.idle()).await
    }

    async fn stop(&self, ids: &str) -> fdo::Result<String> {
        let ids: Vec<ProcId> = parse(ids)?;
        self.slow(move |b| b.stop(&ids)).await
    }

    fn get_config(&self) -> fdo::Result<String> {
        json(&self.backend.config())
    }

    async fn set_config(
        &self,
        config: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let config = parse::<Config>(config)?.sanitized();
        let text = json(&config)?;
        {
            let mut announced = self.announced.lock().unwrap();
            self.backend
                .set_config(config.clone())
                .map_err(fdo::Error::Failed)?;
            *announced = config;
        }
        Ok(Self::config_changed(&emitter, &text).await?)
    }

    fn set_windows(&self, pids: Vec<u32>) {
        self.backend.set_windows(pids);
    }

    #[zbus(signal)]
    async fn totals(emitter: &SignalEmitter<'_>, totals: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn config_changed(emitter: &SignalEmitter<'_>, config: &str) -> zbus::Result<()>;
}

/// Serves the bus until the connection drops.
pub fn run(backend: Arc<dyn Backend>) -> Result<(), String> {
    let latest = Arc::new(Mutex::new(to_string(&backend.totals()).unwrap_or_default()));
    let announced = Arc::new(Mutex::new(backend.config()));
    let monitor = Monitor {
        backend: backend.clone(),
        latest: latest.clone(),
        announced: announced.clone(),
    };
    let bus = connect(monitor).map_err(|e| match e {
        zbus::Error::NameTaken => {
            format!("another perchd is already running ({BUS_NAME} is taken)")
        }
        e => format!("cannot serve the session bus: {e}"),
    })?;
    backend.start();

    let emit = |signal: &str, text: &str| {
        bus.emit_signal(None::<&str>, OBJECT_PATH, BUS_NAME, signal, &text)
            .map_err(|e| e.to_string())
    };
    loop {
        std::thread::sleep(Duration::from_secs(backend.config().refresh_secs.into()));
        let text = to_string(&backend.totals()).unwrap_or_default();
        latest.lock().unwrap().clone_from(&text);
        emit("Totals", &text)?;

        let changed = {
            let mut announced = announced.lock().unwrap();
            let current = backend.config();
            (*announced != current).then(|| {
                *announced = current;
                to_string(&*announced).unwrap_or_default()
            })
        };
        if let Some(text) = changed {
            emit("ConfigChanged", &text)?;
        }
    }
}

fn connect(monitor: Monitor) -> zbus::Result<zbus::blocking::Connection> {
    zbus::blocking::connection::Builder::session()?
        .allow_name_replacements(false)
        .replace_existing_names(false)
        .serve_at(OBJECT_PATH, monitor)?
        .name(BUS_NAME)?
        .build()
}
