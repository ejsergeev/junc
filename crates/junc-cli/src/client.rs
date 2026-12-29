// SPDX-License-Identifier: GPL-3.0-or-later

//! The daemon over D-Bus, as blocking calls with [`ErrorBody`] errors.

use crate::edit::Result;
use junc_core::model::Config;
use junc_core::store::Store;
use junc_ipc::view::Describe;
use junc_ipc::{
    DaemonProxy, EditFailed, ErrorBody, JunctionProxy, edit_config, error_body, junction_path,
};
use zbus::Connection;
use zbus::proxy::CacheProperties;

/// An answer from juncd that does not parse: junc and juncd differ.
fn unexpected_answer(e: &serde_json::Error) -> ErrorBody {
    ErrorBody::new(
        junc_ipc::codes::INTERNAL,
        format!("unexpected answer from juncd: {e}"),
        Some("Are junc and juncd the same version?"),
    )
}

/// An error from zbus: "not running" when nobody owns juncd's name, the
/// cause when juncd or the bus cannot be reached for another reason.
fn failed(e: &zbus::Error) -> ErrorBody {
    let message = match e {
        zbus::Error::MethodError(name, _, _) => match name.as_str() {
            "org.freedesktop.DBus.Error.ServiceUnknown"
            | "org.freedesktop.DBus.Error.NameHasNoOwner"
            | "org.freedesktop.DBus.Error.Spawn.ServiceNotFound" => {
                "the JUNC daemon is not running".to_owned()
            }
            "org.freedesktop.DBus.Error.NoReply" => format!("cannot reach the JUNC daemon: {e}"),
            _ => return error_body(e),
        },
        _ => format!("cannot reach the JUNC daemon: {e}"),
    };
    ErrorBody::new(
        "E_DAEMON_UNAVAILABLE",
        message,
        Some("Start it: systemctl --user start juncd"),
    )
}

/// A session bus connection to juncd.
#[derive(Debug)]
pub struct Client {
    conn: Connection,
    daemon: DaemonProxy<'static>,
}

impl Client {
    /// Connects to the session bus. Does not check that juncd runs; the
    /// first call does.
    pub fn connect() -> Result<Self> {
        zbus::block_on(async {
            let conn = Connection::session().await.map_err(|e| failed(&e))?;
            let daemon = DaemonProxy::builder(&conn)
                .cache_properties(CacheProperties::No)
                .build()
                .await
                .map_err(|e| failed(&e))?;
            Ok(Self { conn, daemon })
        })
    }

    /// Whether juncd runs now. Unlike a method call, asking does not
    /// start it through D-Bus activation.
    pub fn running(&self) -> bool {
        zbus::block_on(async {
            let dbus = zbus::fdo::DBusProxy::new(&self.conn).await?;
            let name = zbus::names::BusName::try_from(junc_ipc::BUS_NAME)?;
            dbus.name_has_owner(name).await.map_err(zbus::Error::from)
        })
        .unwrap_or(false)
    }

    /// Describe, but only from a daemon that already runs.
    pub fn describe_if_running(&self) -> Option<Describe> {
        self.running().then(|| self.describe().ok()).flatten()
    }

    pub fn describe(&self) -> Result<Describe> {
        zbus::block_on(self.describe_async())
    }

    /// A daemon proxy that follows property changes (`junc watch`): the
    /// one for calls does not cache properties, and zbus reports changes
    /// only of cached ones.
    pub async fn watching(&self) -> Result<DaemonProxy<'static>> {
        DaemonProxy::new(&self.conn).await.map_err(|e| failed(&e))
    }

    /// [`Self::describe`] inside an async context.
    pub async fn describe_async(&self) -> Result<Describe> {
        let text = self.daemon.describe().await.map_err(|e| failed(&e))?;
        serde_json::from_str(&text).map_err(|e| unexpected_answer(&e))
    }

    /// Setups that can be imported (F13).
    pub fn scan_importable(&self) -> Result<Vec<junc_core::import::Importable>> {
        let text = zbus::block_on(self.daemon.scan_importable()).map_err(|e| failed(&e))?;
        serde_json::from_str(&text).map_err(|e| unexpected_answer(&e))
    }

    pub fn get_config(&self) -> Result<(String, u64)> {
        zbus::block_on(self.daemon.get_config()).map_err(|e| failed(&e))
    }

    /// The config in use, parsed, with its revision.
    pub fn config(&self) -> Result<(Config, u64)> {
        let (text, rev) = self.get_config()?;
        let store =
            Store::open(&text, "junctions.toml").map_err(|d| ErrorBody::from_diagnostics(&d))?;
        Ok((store.config().clone(), rev))
    }

    pub fn apply(&self, text: &str, expected: u64) -> Result<(u64, String)> {
        zbus::block_on(self.daemon.apply(text, expected)).map_err(|e| failed(&e))
    }

    /// Dry run of a config text against the live graph.
    pub fn plan(&self, text: &str) -> Result<junc_ipc::plan::PlanView> {
        let json = zbus::block_on(self.daemon.plan(text)).map_err(|e| failed(&e))?;
        serde_json::from_str(&json).map_err(|e| unexpected_answer(&e))
    }

    /// Answers a `link_overridden` notice: `restore` or `leave`.
    pub fn resolve_link(&self, junction: &str, reference: &str, action: &str) -> Result<u64> {
        zbus::block_on(self.daemon.resolve_link(junction, reference, action))
            .map_err(|e| failed(&e))
    }

    pub fn create_junction(&self, name: &str) -> Result<(String, u64)> {
        let (path, rev) =
            zbus::block_on(self.daemon.create_junction(name)).map_err(|e| failed(&e))?;
        Ok((path.as_str().to_owned(), rev))
    }

    /// Calls `f` on the Junction object of `id`.
    pub fn junction<T>(
        &self,
        id: &str,
        f: impl AsyncFnOnce(&JunctionProxy<'_>) -> zbus::Result<T>,
    ) -> Result<T> {
        zbus::block_on(async {
            let proxy = JunctionProxy::builder(&self.conn)
                .path(junction_path(id))
                .cache_properties(CacheProperties::No)
                .build()
                .await?;
            f(&proxy).await
        })
        .map_err(|e| failed(&e))
    }

    /// [`Client::edit`] of the Junction called `name` (id or name, any
    /// case): `f` gets its index; the result carries its name as shown.
    pub fn edit_junction<T>(
        &self,
        name: &str,
        mut f: impl FnMut(&mut Config, usize) -> Result<T>,
    ) -> Result<(T, u64, String)> {
        let mut shown = String::new();
        let (t, rev) = self.edit(|cfg| {
            let i = crate::edit::find(cfg, name)?;
            shown.clone_from(&cfg.junction[i].name);
            f(cfg, i)
        })?;
        Ok((t, rev, shown))
    }

    /// Reads the config, lets `f` change it, and applies the result with
    /// the user's comments kept; see [`junc_ipc::edit_config`].
    pub fn edit<T>(&self, f: impl FnMut(&mut Config) -> Result<T>) -> Result<(T, u64)> {
        zbus::block_on(edit_config(&self.daemon, f)).map_err(|e| match e {
            EditFailed::Edit(e) => e,
            EditFailed::Config(d) => ErrorBody::from_diagnostics(&d),
            EditFailed::Daemon(e) | EditFailed::KeptChanging(e) => failed(&e),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn method_error(name: &'static str) -> zbus::Error {
        let call = zbus::Message::method_call("/", "Ping")
            .build(&())
            .expect("a message");
        let name = zbus::names::ErrorName::try_from(name).expect("a name");
        zbus::Error::MethodError(name.into(), Some("why".into()), call)
    }

    #[test]
    fn only_a_missing_daemon_reads_as_not_running() {
        let gone = failed(&method_error("org.freedesktop.DBus.Error.ServiceUnknown"));
        assert_eq!(gone.code, "E_DAEMON_UNAVAILABLE");
        assert_eq!(gone.message, "the JUNC daemon is not running");

        for e in [
            method_error("org.freedesktop.DBus.Error.NoReply"),
            zbus::Error::Failure("why".into()),
        ] {
            let body = failed(&e);
            assert_eq!(body.code, "E_DAEMON_UNAVAILABLE");
            assert!(
                body.message.starts_with("cannot reach the JUNC daemon: ")
                    && body.message.contains("why"),
                "{}",
                body.message
            );
        }

        let other = failed(&method_error("org.freedesktop.DBus.Error.AccessDenied"));
        assert_eq!(other.code, "org.freedesktop.DBus.Error.AccessDenied");
    }
}
