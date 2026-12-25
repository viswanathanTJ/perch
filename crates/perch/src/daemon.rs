//! The session-bus side of `org.perch.Monitor1`. Every call is async on the GTK main loop.
use gtk::glib::variant::ToVariant;
use gtk::{gio, glib};
use perch_proto::*;

const TIMEOUT_MS: i32 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Nothing owns the bus name, or it stopped answering.
    Absent,
    Failed(String),
}

impl From<glib::Error> for Error {
    fn from(error: glib::Error) -> Error {
        let gone = [
            gio::DBusError::ServiceUnknown,
            gio::DBusError::NameHasNoOwner,
            gio::DBusError::NoReply,
            gio::DBusError::Disconnected,
            gio::DBusError::Timeout,
        ];
        if error.matches(gio::IOErrorEnum::TimedOut) || gone.into_iter().any(|e| error.matches(e)) {
            Error::Absent
        } else {
            Error::Failed(error.message().to_string())
        }
    }
}

fn malformed(error: serde_json::Error) -> Error {
    Error::Failed(format!("unreadable data: {error}"))
}

#[derive(Clone)]
pub struct Daemon {
    bus: gio::DBusConnection,
}

impl Daemon {
    pub async fn connect() -> Result<Daemon, Error> {
        Ok(Daemon {
            bus: gio::bus_get_future(gio::BusType::Session).await?,
        })
    }

    async fn send(
        &self,
        method: &str,
        argument: Option<String>,
        reply: &str,
    ) -> Result<glib::Variant, glib::Error> {
        let parameters = argument.map(|a| (a,).to_variant());
        let reply = glib::VariantTy::new(reply).expect("a literal signature");
        let call = self.bus.call_future(
            Some(BUS_NAME),
            OBJECT_PATH,
            BUS_NAME,
            method,
            parameters.as_ref(),
            Some(reply),
            gio::DBusCallFlags::NONE,
            TIMEOUT_MS,
        );
        call.await
    }

    async fn call(
        &self,
        method: &str,
        argument: Option<String>,
        reply: &str,
    ) -> Result<glib::Variant, Error> {
        Ok(self.send(method, argument, reply).await?)
    }

    async fn text(&self, method: &str, argument: Option<String>) -> Result<String, Error> {
        let reply = self.call(method, argument, "(s)").await?;
        Ok(reply.child_value(0).str().unwrap_or_default().to_string())
    }

    pub async fn totals(&self) -> Result<Totals, Error> {
        serde_json::from_str(&self.text("GetTotals", None).await?).map_err(malformed)
    }

    pub async fn apps(&self) -> Result<AppList, Error> {
        serde_json::from_str(&self.text("GetApps", None).await?).map_err(malformed)
    }

    /// `None` from an older `perchd`, which has no such method.
    pub async fn hardware(&self) -> Result<Option<Hardware>, Error> {
        let reply = match self.send("GetHardware", None, "(s)").await {
            Ok(reply) => reply,
            Err(error) if error.matches(gio::DBusError::UnknownMethod) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let text = reply.child_value(0);
        serde_json::from_str(text.str().unwrap_or_default())
            .map(Some)
            .map_err(malformed)
    }

    /// What every graph draws. `None` from an older `perchd`, which records none.
    pub async fn history(&self, range: Range) -> Result<Option<History>, Error> {
        let range = serde_json::to_value(range).map_err(malformed)?;
        let range = range.as_str().unwrap_or_default().to_string();
        let reply = match self.send("GetHistory", Some(range), "(s)").await {
            Ok(reply) => reply,
            Err(error) if error.matches(gio::DBusError::UnknownMethod) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let text = reply.child_value(0);
        serde_json::from_str(text.str().unwrap_or_default())
            .map(Some)
            .map_err(malformed)
    }

    /// `None` lets the computer sleep again.
    pub async fn set_awake(&self, request: Option<AwakeRequest>) -> Result<(), Error> {
        let request = serde_json::to_string(&request).map_err(malformed)?;
        self.call("SetAwake", Some(request), "()").await.map(drop)
    }

    pub async fn stop(&self, ids: &[ProcId]) -> Result<Vec<StopResult>, Error> {
        let ids = serde_json::to_string(ids).map_err(malformed)?;
        serde_json::from_str(&self.text("Stop", Some(ids)).await?).map_err(malformed)
    }

    pub async fn config(&self) -> Result<Config, Error> {
        serde_json::from_str(&self.text("GetConfig", None).await?).map_err(malformed)
    }

    pub async fn set_config(&self, config: &Config) -> Result<(), Error> {
        let text = serde_json::to_string(config).map_err(malformed)?;
        self.call("SetConfig", Some(text), "()").await.map(drop)
    }

    /// Lives as long as the returned handle.
    pub fn on_config_changed(
        &self,
        callback: impl Fn(Config) + 'static,
    ) -> gio::SignalSubscription {
        self.bus.subscribe_to_signal(
            Some(BUS_NAME),
            Some(BUS_NAME),
            Some("ConfigChanged"),
            Some(OBJECT_PATH),
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| {
                let text = signal.parameters.try_child_value(0);
                if let Some(Ok(config)) = text
                    .as_ref()
                    .and_then(|t| t.str())
                    .map(serde_json::from_str)
                {
                    callback(config);
                }
            },
        )
    }

    /// Calls `callback` when a daemon takes the bus name.
    pub fn on_appeared(&self, callback: impl Fn() + 'static) {
        // The watch lasts until the process exits, which is when the window closes.
        gio::bus_watch_name_on_connection(
            &self.bus,
            BUS_NAME,
            gio::BusNameWatcherFlags::NONE,
            move |_, _, _| callback(),
            |_, _| {},
        );
    }
}
