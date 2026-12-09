//! What every D-Bus source does the same way: keep, on a thread of its own, what its bus last said about the layout.
//!
//! The thread connects, subscribes to the changes, reads, and reads again at each change; [`Followed::active`] only
//! copies the last answer, so a poll never waits on the bus ([ADR 0013](../../../../docs/adr/0013-desktop-integrations.md)).
//! A read that fails or takes longer than the timeout leaves the source absent until the next change. A bus that
//! cannot be reached is tried again after [`RETRY`].

use std::future::poll_fn;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::task::Poll;
use std::time::{Duration, Instant};

use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::xkb::Names;
use zbus::export::futures_core::Stream;
use zbus::names::BusName;
use zbus::{Connection, block_on, fdo};

use super::{Found, Source};

/// How long a read may take before the source counts as absent.
pub const TIMEOUT: Duration = Duration::from_secs(2);

/// How long to wait before connecting again after a bus that could not be reached or that went away.
const RETRY: Duration = Duration::from_secs(5);

/// Something changed: read again.
pub type Changes = Pin<Box<dyn Stream<Item = ()>>>;

struct Tick<S>(S);

impl<S: Stream + Unpin> Stream for Tick<S> {
    type Item = ();

    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.0)
            .poll_next(cx)
            .map(|item| item.map(|_| ()))
    }
}

/// A typed signal stream as a change; the stream drops what is not from the owner of the name it was made for.
pub fn change<S: Stream + Unpin + 'static>(stream: S) -> Changes {
    Box::pin(Tick(stream))
}

/// Changes of the owner of the well-known `name`: the service started, or went away.
///
/// # Errors
/// When the bus does not answer.
pub async fn owner_changes(conn: &Connection, name: &'static str) -> zbus::Result<Changes> {
    let bus = fdo::DBusProxy::new(conn).await?;
    Ok(change(
        bus.receive_name_owner_changed_with_args(&[(0, name)])
            .await?,
    ))
}

/// Whether `name` has an owner now.
///
/// # Errors
/// When the bus does not answer.
pub async fn has_owner(conn: &Connection, name: &'static str) -> zbus::Result<bool> {
    Ok(fdo::DBusProxy::new(conn)
        .await?
        .name_has_owner(BusName::try_from(name)?)
        .await?)
}

/// A source's side of the D-Bus: what it listens to and how it reads.
pub trait Backend: Send + 'static {
    const SOURCE: Source;

    /// The streams that say something changed. They are made before the first read, so no change falls between.
    async fn changes(&self, conn: &Connection) -> zbus::Result<Vec<Changes>>;

    /// The active layout; `None` when this source has none to give.
    async fn read(&self, conn: &Connection) -> zbus::Result<Option<Names>>;
}

#[derive(Default)]
struct State {
    found: Option<Found>,
    /// Whether a read has ended, or the bus could not be reached, since the start.
    settled: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    settled: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A source's thread and what it last said.
pub struct Followed {
    shared: Arc<Shared>,
}

impl Followed {
    /// Starts following `backend` on the bus at `address`; the thread ends once this value is dropped and the bus
    /// says something next.
    #[must_use]
    pub fn start<B: Backend>(backend: B, address: BusAddress, timeout: Duration) -> Self {
        let shared = Arc::new(Shared::default());
        let weak = Arc::downgrade(&shared);
        std::thread::spawn(move || {
            block_on(async move {
                while follow(&backend, &address, timeout, &weak).await.is_some() {
                    std::thread::sleep(RETRY);
                }
            });
        });
        Self { shared }
    }

    /// The last answer.
    #[must_use]
    pub fn active(&self) -> Option<Found> {
        self.shared.state().found.clone()
    }

    /// Waits until the first read has ended, for at most `wait`, so the first poll has an answer to give.
    pub fn settle(&self, wait: Duration) {
        let until = Instant::now() + wait;
        let mut state = self.shared.state();
        while !state.settled {
            let Some(left) = until.checked_duration_since(Instant::now()) else {
                return;
            };
            state = self
                .shared
                .settled
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// Keeps one connection's worth of answers: `Some` when the connection could not be made or went away, `None` once
/// the owning [`Followed`] is gone.
async fn follow<B: Backend>(
    backend: &B,
    address: &BusAddress,
    timeout: Duration,
    shared: &Weak<Shared>,
) -> Option<()> {
    let set = |names: Option<Names>| {
        let shared = shared.upgrade()?;
        let mut state = shared.state();
        state.found = names.map(|names| Found {
            source: B::SOURCE,
            names,
        });
        state.settled = true;
        shared.settled.notify_all();
        Some(())
    };
    let Ok(conn) = address.connect().await else {
        return set(None);
    };
    let Ok(mut changes) = backend.changes(&conn).await else {
        return set(None);
    };
    loop {
        let read = within(timeout, backend.read(&conn)).await;
        set(read.and_then(Result::ok).flatten())?;
        if any(&mut changes).await.is_none() {
            return Some(());
        }
    }
}

/// The result of `future`, or `None` when it took longer than `timeout`.
pub(crate) async fn within<T>(timeout: Duration, future: impl Future<Output = T>) -> Option<T> {
    zruntime::SharedRuntime::current()
        .ok()?
        .timeout(timeout, future)
        .await
        .ok()
}

/// Waits for a change on any of the streams; `None` when one of them ended: the connection is gone.
pub(crate) async fn any(streams: &mut [Changes]) -> Option<()> {
    poll_fn(|cx| {
        for stream in streams.iter_mut() {
            if let Poll::Ready(change) = stream.as_mut().poll_next(cx) {
                return Poll::Ready(change);
            }
        }
        Poll::Pending
    })
    .await
}
