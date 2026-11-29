// SPDX-License-Identifier: GPL-3.0-or-later

//! A light PipeWire observer for re-link timing (B29, `junc-bench`): it listens to the
//! registry only, binds nothing and never waits for a round trip, so the
//! times it reports are when the server announced each object, not when a
//! JUNC backend finished its own batching.

use pipewire as pw;
use pw::types::ObjectType;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

/// What the registry announced, and when.
#[derive(Debug, Clone)]
pub enum Seen {
    /// A node appeared with this `node.name`.
    Node { id: u32, name: String },
    /// A port of this node appeared.
    Port { id: u32, node: u32 },
    /// A link appeared between these nodes.
    Link { id: u32, from: u32, to: u32 },
    /// An object went away.
    Gone { id: u32 },
}

/// The observer thread; dropping it stops the thread.
pub struct Light {
    tx: pw::channel::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Light {
    /// Connects to the session's PipeWire and reports every node and link
    /// global, stamped as it arrives.
    pub fn spawn() -> std::io::Result<(Self, Receiver<(Instant, Seen)>)> {
        pw::init();
        let (out, rx) = channel();
        let (tx, quit) = pw::channel::channel();
        let thread = std::thread::Builder::new()
            .name("light".into())
            .spawn(move || serve(&out, quit))?;
        Ok((
            Self {
                tx,
                thread: Some(thread),
            },
            rx,
        ))
    }
}

impl std::fmt::Debug for Light {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Light").finish_non_exhaustive()
    }
}

impl Drop for Light {
    fn drop(&mut self) {
        let _ = self.tx.send(());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn number(props: Option<&pw::spa::utils::dict::DictRef>, key: &str) -> Option<u32> {
    props?.get(key)?.parse().ok()
}

fn serve(out: &Sender<(Instant, Seen)>, quit: pw::channel::Receiver<()>) {
    let Ok(mainloop) = pw::main_loop::MainLoopRc::new(None) else {
        return;
    };
    let Ok(context) = pw::context::ContextRc::new(&mainloop, None) else {
        return;
    };
    let Ok(core) = context.connect_rc(None) else {
        return;
    };
    let Ok(registry) = core.get_registry_rc() else {
        return;
    };
    let (o1, o2) = (out.clone(), out.clone());
    let _listener = registry
        .add_listener_local()
        .global(move |g| {
            let t = Instant::now();
            let seen = match g.type_ {
                ObjectType::Node => Seen::Node {
                    id: g.id,
                    name: g
                        .props
                        .and_then(|p| p.get("node.name"))
                        .unwrap_or("")
                        .to_owned(),
                },
                ObjectType::Port => {
                    let Some(node) = number(g.props, "node.id") else {
                        return;
                    };
                    Seen::Port { id: g.id, node }
                }
                ObjectType::Link => {
                    let (Some(from), Some(to)) = (
                        number(g.props, "link.output.node"),
                        number(g.props, "link.input.node"),
                    ) else {
                        return;
                    };
                    Seen::Link { id: g.id, from, to }
                }
                _ => return,
            };
            let _ = o1.send((t, seen));
        })
        .global_remove(move |id| {
            let _ = o2.send((Instant::now(), Seen::Gone { id }));
        })
        .register();
    let ml = mainloop.downgrade();
    let _attached = quit.attach(mainloop.loop_(), move |()| {
        if let Some(ml) = ml.upgrade() {
            ml.quit();
        }
    });
    mainloop.run();
}

/// The nodes and links the observer has seen so far.
#[derive(Debug, Default)]
pub struct View {
    /// Node id to `node.name`.
    pub nodes: HashMap<u32, String>,
    /// Link id to (output node, input node).
    pub links: HashMap<u32, (u32, u32)>,
    /// Port id to its node.
    pub ports: HashMap<u32, u32>,
}

impl View {
    /// Applies one announcement.
    pub fn apply(&mut self, s: &Seen) {
        match s {
            Seen::Node { id, name } => {
                self.nodes.insert(*id, name.clone());
            }
            Seen::Port { id, node } => {
                self.ports.insert(*id, *node);
            }
            Seen::Link { id, from, to } => {
                self.links.insert(*id, (*from, *to));
            }
            Seen::Gone { id } => {
                self.nodes.remove(id);
                self.links.remove(id);
                self.ports.remove(id);
            }
        }
    }

    /// How many ports node `node` has.
    pub fn ports_of(&self, node: u32) -> usize {
        self.ports.values().filter(|n| **n == node).count()
    }

    /// Links from node `from` into any of JUNC's nodes.
    pub fn links_into_junc(&self, from: u32) -> usize {
        self.links
            .values()
            .filter(|(f, t)| {
                *f == from && self.nodes.get(t).is_some_and(|n| n.starts_with("junc."))
            })
            .count()
    }
}
