// SPDX-License-Identifier: GPL-3.0-or-later

//! One JUNC window per session (architecture §7.1): the first junc-gui
//! owns [`NAME`] on the session bus and serves the freedesktop
//! `org.freedesktop.Application` interface there; another junc-gui, from
//! the launcher, the menu or a key, asks it to show its window and ends.
//! Without a session bus every junc-gui runs on its own.

use std::collections::HashMap;
use std::sync::Arc;
use zbus::OwnedVariant as OwnedValue;
use zbus::fdo::{RequestNameFlags, RequestNameReply};

/// The GUI's bus name (the daemon's is `io.github.ejsergeev.Junc1`).
pub const NAME: &str = "io.github.ejsergeev.JuncGui";
/// Where the interface is served, as the freedesktop spec derives it.
pub const PATH: &str = "/io/github/ejsergeev/JuncGui";
const IFACE: &str = "org.freedesktop.Application";

type Show = Arc<dyn Fn() + Send + Sync>;

struct Application {
    show: Show,
}

#[zbus::interface(name = "org.freedesktop.Application")]
impl Application {
    fn activate(&self, _platform_data: HashMap<String, OwnedValue>) {
        (self.show)();
    }

    fn open(&self, _uris: Vec<String>, _platform_data: HashMap<String, OwnedValue>) {
        (self.show)();
    }

    fn activate_action(
        &self,
        _name: String,
        _parameter: Vec<OwnedValue>,
        _platform_data: HashMap<String, OwnedValue>,
    ) {
    }
}

/// What claiming the session's JUNC window came to.
pub enum Claim {
    /// This process is the one; keep the value for as long as it runs.
    First(Instance),
    /// Another junc-gui runs and was asked to show its window.
    Running,
}

impl std::fmt::Debug for Claim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::First(_) => "First",
            Self::Running => "Running",
        })
    }
}

/// The owned name; dropping it gives the name up.
pub struct Instance {
    _conn: zbus::Connection,
}

impl std::fmt::Debug for Instance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Instance").finish_non_exhaustive()
    }
}

/// Claims [`NAME`] on `address` (tests) or the session bus. `show` runs on
/// a D-Bus thread when another junc-gui starts. Fails without a bus.
pub fn claim(
    address: Option<&str>,
    show: impl Fn() + Send + Sync + 'static,
) -> zbus::Result<Claim> {
    let show: Show = Arc::new(show);
    zbus::block_on(async {
        let builder = match address {
            Some(a) => zbus::connection::Builder::address(a),
            None => zbus::connection::Builder::session(),
        };
        let conn = builder.serve_at(PATH, Application { show }).build().await?;
        let reply = conn
            .request_name_with_flags(NAME, RequestNameFlags::DO_NOT_QUEUE)
            .await;
        match reply {
            Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {
                Ok(Claim::First(Instance { _conn: conn }))
            }
            Ok(RequestNameReply::Exists | RequestNameReply::InQueue)
            | Err(zbus::Error::NameTaken) => {
                let none: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
                conn.call_method(Some(NAME), PATH, Some(IFACE), "Activate", &(none,))
                    .await?;
                Ok(Claim::Running)
            }
            Err(e) => Err(e),
        }
    })
}
