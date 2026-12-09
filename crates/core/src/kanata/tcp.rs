//! A client for kanata's TCP server: one connection that both asks and follows (ADR 0003).
//!
//! [`KanataLink`] is the seam the bridge and the tests use: commands go in with [`KanataLink::send`], [`Event`]s come
//! out of [`KanataLink::events`]. [`TcpLink`] is the real one: a std thread with a blocking socket that connects to
//! `addr` (the app passes `127.0.0.1:<port>`; nothing here reads the environment), says `Hello`, and keeps the
//! connection, reconnecting with a capped exponential backoff whenever it drops or is refused.
//!
//! What a session looks like:
//! 1. `Hello` goes out. `HelloOk` with a version at least [`PINNED_VERSION`](super::PINNED_VERSION) gives
//!    [`Event::Connected`]. [`Event::TooOld`] and the link is finished when: an `Error` answer comes (a kanata that
//!    does not know `Hello`), the version is lower or unparsable, nothing answers within [`Timing::hello_timeout`],
//!    or three connections in a row close before `HelloOk` (an old kanata or a foreign process on the port, ADR
//!    0003; a kanata that is merely restarting is refused, not closed, so it does not count).
//! 2. kanata pushes `LayerChange` to every client, once on connect and after each reload, so there is nothing to
//!    subscribe to (`Subscribe` does not exist in v1.12.0). Lines that arrive before `HelloOk` (the first
//!    `LayerChange`) are delivered after `Connected`.
//! 3. While the link is alive, a [`Command::Reload`] ends in exactly one [`Event::ReloadDone`]. A `ReloadResult`
//!    with `timeout_ms` is [`ReloadOutcome::Unknown`] (its `ok` is the previous reload's). So is silence past the
//!    timeout plus [`Timing::reload_grace`]: kanata always answers by its own timeout, so the client drops the
//!    connection and reconnects, which also means a late answer can never be taken for a newer reload's. A connection
//!    lost meanwhile is Unknown too. Callers treat unknown as a failure.
//! 4. A server `Error{msg}` is [`Event::ServerError`]. Anything else the client does not know is ignored. A line
//!    longer than 64 KiB is a protocol error and the connection is dropped.
//!
//! After [`Event::TooOld`] the link is finished: it keeps the events receiver open, answers every
//! [`Command::Reload`] with [`ReloadOutcome::Failed`] ("kanata link closed") and ignores other commands, until it is
//! dropped. The thread ends when the [`TcpLink`] is dropped.

pub mod protocol;

#[cfg(any(test, feature = "fake"))]
// why: a test double behind the `fake` feature: a broken fake or a misused one is a failed test, so it panics where the
// real implementation returns an error
#[expect(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "a test double panics on misuse"
)]
pub mod fake;
#[cfg(test)]
mod tests;

use super::locate::Version;
use protocol::{ClientMessage, Incoming, ServerMessage, ServerResponse};
use std::io::{BufRead, BufReader, ErrorKind, Read as _, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

/// What the app asks of kanata. Only commands ADR 0003 lets it send exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Answered by [`Event::LayerNames`].
    RequestLayerNames,
    /// Answered by [`Event::CurrentLayerName`].
    RequestCurrentLayerName,
    /// Answered by [`Event::CurrentLayerInfo`]: the active layer's name and its source text from the config.
    RequestCurrentLayerInfo,
    /// Switches the active layer; kanata answers with a `LayerChange` push.
    ChangeLayer { name: String },
    /// Reloads the config file kanata runs, waiting up to `timeout` for kanata to finish; answered by one
    /// [`Event::ReloadDone`].
    Reload { timeout: Duration },
}

/// How a reload ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReloadOutcome {
    /// kanata runs the new config; the active layer is back on the first deflayer.
    Ok,
    /// kanata kept the old config (it did not parse), or the reload was not sent.
    Failed { msg: String },
    /// Timed out or the connection was lost: whether kanata applied it is not known. Treat as a failure.
    Unknown,
}

/// What the link tells the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// `HelloOk` arrived and the version is supported. Sent again after each reconnect.
    Connected {
        version: String,
        protocol: u8,
        capabilities: Vec<String>,
    },
    /// The server does not speak the protocol the app needs; the link is finished (see the module docs). `version` is what `HelloOk`
    /// reported, or None when there was no usable `HelloOk`.
    TooOld {
        version: Option<String>,
    },
    /// The active layer, pushed by kanata.
    LayerChange {
        name: String,
    },
    LayerNames {
        names: Vec<String>,
    },
    CurrentLayerName {
        name: String,
    },
    /// The active layer and the `deflayer` text of it, as kanata read it from the config.
    CurrentLayerInfo {
        name: String,
        cfg_text: String,
    },
    /// kanata reloaded its config; `path` is the file it names. The app compares it with the reloads it asked for.
    ConfigFileReload {
        path: String,
    },
    ReloadDone(ReloadOutcome),
    /// kanata's `Error{msg}`, or a `status: Error` answer that no reload was waiting for.
    ServerError {
        msg: String,
    },
    /// The connection was lost; the link is already trying again.
    Disconnected,
}

/// A connection to kanata, real or fake: the interface the bridge and the end-to-end tests use.
pub trait KanataLink {
    /// Queues a command. A command sent while not connected, or after [`Event::TooOld`], is dropped, except
    /// [`Command::Reload`], which is answered with [`ReloadOutcome::Failed`] (so every reload gets its one
    /// [`Event::ReloadDone`] while the link is alive, and also when it is finished).
    fn send(&self, command: Command);

    /// The events, oldest first. After [`Event::TooOld`] no more come.
    fn events(&self) -> &Receiver<Event>;
}

impl<T: KanataLink + ?Sized> KanataLink for Box<T> {
    fn send(&self, command: Command) {
        (**self).send(command);
    }

    fn events(&self) -> &Receiver<Event> {
        (**self).events()
    }
}

/// The timing of a [`TcpLink`]; tests shorten it.
#[derive(Debug, Clone)]
pub struct Timing {
    /// How often the thread looks for commands while it waits for the server.
    pub poll: Duration,
    pub connect_timeout: Duration,
    /// How long `Hello` may go unanswered.
    pub hello_timeout: Duration,
    /// The first wait before a new try; it doubles each time up to `backoff_max`.
    pub backoff_initial: Duration,
    pub backoff_max: Duration,
    /// A connection that lasted at least this long starts the backoff over; a shorter one (kanata crash-looping)
    /// keeps it growing.
    pub stable_after: Duration,
    /// Added to a reload's timeout before the client gives up on kanata's answer.
    pub reload_grace: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            poll: Duration::from_millis(25),
            connect_timeout: Duration::from_secs(1),
            hello_timeout: Duration::from_secs(2),
            backoff_initial: Duration::from_millis(100),
            backoff_max: Duration::from_secs(5),
            stable_after: Duration::from_secs(5),
            reload_grace: Duration::from_secs(2),
        }
    }
}

/// The longest line the client accepts, newline excluded.
const MAX_LINE: usize = 64 * 1024;

/// Connections in a row that close before `HelloOk` before the client calls the server too old.
const MAX_EARLY_CLOSES: u32 = 3;

/// The waits between tries: `backoff_initial`, doubling up to `backoff_max`.
struct Backoff<'a> {
    timing: &'a Timing,
    next: Duration,
}

impl<'a> Backoff<'a> {
    fn new(timing: &'a Timing) -> Self {
        Self {
            timing,
            next: timing.backoff_initial,
        }
    }

    /// The wait before the next try, given how long the last connection lasted (None: it never came up).
    fn next_wait(&mut self, lasted: Option<Duration>) -> Duration {
        if lasted.is_some_and(|d| d >= self.timing.stable_after) {
            self.next = self.timing.backoff_initial;
        }
        let wait = self.next;
        self.next = (wait * 2).min(self.timing.backoff_max);
        wait
    }
}

/// The real [`KanataLink`]: a thread that owns the socket. Dropping it stops the thread.
pub struct TcpLink {
    commands: Sender<Command>,
    events: Receiver<Event>,
    attempts: Arc<AtomicUsize>,
}

impl TcpLink {
    /// Starts connecting to `addr`; returns at once.
    #[must_use]
    pub fn connect(addr: SocketAddr, timing: Timing) -> Self {
        let (commands, command_rx) = mpsc::channel();
        let (event_tx, events) = mpsc::channel();
        let attempts = Arc::new(AtomicUsize::new(0));
        let worker = Worker {
            addr,
            timing,
            commands: command_rx,
            events: event_tx,
            attempts: attempts.clone(),
        };
        thread::spawn(move || {
            // Err(Stop) is the normal way out: the link was dropped.
            let _ = worker.run();
        });
        Self {
            commands,
            events,
            attempts,
        }
    }

    /// How many times the link has tried to connect so far, refused tries included.
    #[must_use]
    pub fn attempts(&self) -> usize {
        self.attempts.load(Ordering::Relaxed)
    }
}

impl KanataLink for TcpLink {
    fn send(&self, command: Command) {
        // The thread only ends when the link is dropped, which cannot happen while this is called.
        let _ = self.commands.send(command);
    }

    fn events(&self) -> &Receiver<Event> {
        &self.events
    }
}

/// The link was dropped (or the thread has nobody to talk to): stop.
struct Stop;

enum Outcome {
    /// The connection ended or never came up; `lasted` is how long it was up after `HelloOk`, None if it never was.
    Lost {
        lasted: Option<Duration>,
    },
    /// A connection was made and closed (or reset) before `HelloOk`.
    ClosedBeforeHello,
    TooOld,
}

/// A reload that has been sent and not yet answered.
struct Pending {
    awaiting_status: bool,
    deadline: Instant,
}

struct Worker {
    addr: SocketAddr,
    timing: Timing,
    commands: Receiver<Command>,
    events: Sender<Event>,
    attempts: Arc<AtomicUsize>,
}

/// One line read, or why there is none.
enum Read {
    Line(String),
    /// Nothing within the poll interval.
    Idle,
    /// The server closed the connection, it failed, or a line was too long.
    Closed,
}

struct Conn {
    reader: BufReader<TcpStream>,
    /// Bytes of a line that a read timeout cut short.
    partial: Vec<u8>,
}

impl Conn {
    fn read(&mut self) -> Read {
        // At most one byte past the limit is read, so a flood without a newline cannot grow the buffer.
        let room = u64::try_from((MAX_LINE + 1).saturating_sub(self.partial.len())).unwrap_or(0);
        match (&mut self.reader)
            .take(room)
            .read_until(b'\n', &mut self.partial)
        {
            Ok(0) => Read::Closed,
            Ok(_) if self.partial.ends_with(b"\n") => {
                let line = String::from_utf8_lossy(&self.partial).trim().to_owned();
                self.partial.clear();
                Read::Line(line)
            }
            Ok(_) if self.partial.len() > MAX_LINE => Read::Closed,
            Ok(_) => Read::Idle,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Read::Idle,
            Err(_) => Read::Closed,
        }
    }

    fn write(&mut self, message: &ClientMessage) -> bool {
        self.reader
            .get_mut()
            .write_all(message.to_line().as_bytes())
            .is_ok()
    }
}

impl Worker {
    fn emit(&self, event: Event) -> Result<(), Stop> {
        self.events.send(event).map_err(|_| Stop)
    }

    /// Connect, serve, wait, repeat.
    fn run(&self) -> Result<(), Stop> {
        let mut backoff = Backoff::new(&self.timing);
        let mut early_closes = 0;
        loop {
            self.attempts.fetch_add(1, Ordering::Relaxed);
            let outcome = match TcpStream::connect_timeout(&self.addr, self.timing.connect_timeout)
            {
                Ok(stream) => self.session(stream)?,
                Err(_) => Outcome::Lost { lasted: None },
            };
            let lasted = match outcome {
                Outcome::TooOld => return self.finished(),
                Outcome::ClosedBeforeHello => {
                    early_closes += 1;
                    if early_closes >= MAX_EARLY_CLOSES {
                        self.emit(Event::TooOld { version: None })?;
                        return self.finished();
                    }
                    None
                }
                Outcome::Lost { lasted } => {
                    if lasted.is_some() {
                        early_closes = 0;
                    }
                    lasted
                }
            };
            self.idle_for(backoff.next_wait(lasted))?;
        }
    }

    /// After `TooOld`: answer reloads until the link is dropped.
    fn finished(&self) -> Result<(), Stop> {
        while let Ok(command) = self.commands.recv() {
            self.reject(&command, "kanata link closed")?;
        }
        Ok(())
    }

    /// Waits while not connected; a command that arrives meanwhile is answered as "not connected".
    fn idle_for(&self, wait: Duration) -> Result<(), Stop> {
        let end = Instant::now() + wait;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.commands.recv_timeout(left) {
                Ok(command) => self.reject(&command, "not connected to kanata")?,
                Err(RecvTimeoutError::Timeout) => return Ok(()),
                Err(RecvTimeoutError::Disconnected) => return Err(Stop),
            }
        }
    }

    fn reject(&self, command: &Command, why: &str) -> Result<(), Stop> {
        match command {
            Command::Reload { .. } => self.emit(Event::ReloadDone(ReloadOutcome::Failed {
                msg: why.to_owned(),
            })),
            _ => Ok(()),
        }
    }

    fn session(&self, stream: TcpStream) -> Result<Outcome, Stop> {
        // A socket that cannot be configured is as good as lost.
        if stream.set_read_timeout(Some(self.timing.poll)).is_err()
            || stream.set_nodelay(true).is_err()
        {
            return Ok(Outcome::Lost { lasted: None });
        }
        let mut conn = Conn {
            reader: BufReader::new(stream),
            partial: Vec::new(),
        };
        let early = match self.handshake(&mut conn)? {
            Ok(early) => early,
            Err(outcome) => return Ok(outcome),
        };
        let since = Instant::now();
        let mut pending = None;
        for line in early {
            self.handle_line(&line, &mut pending)?;
        }
        self.serve(&mut conn, &mut pending)?;
        if pending.is_some() {
            self.emit(Event::ReloadDone(ReloadOutcome::Unknown))?;
        }
        self.emit(Event::Disconnected)?;
        Ok(Outcome::Lost {
            lasted: Some(since.elapsed()),
        })
    }

    /// Sends `Hello` and waits for the answer. Ok holds the lines that came before it.
    fn handshake(&self, conn: &mut Conn) -> Result<Result<Vec<String>, Outcome>, Stop> {
        if !conn.write(&ClientMessage::Hello {}) {
            return Ok(Err(Outcome::ClosedBeforeHello));
        }
        let minimum = Version::minimum();
        let deadline = Instant::now() + self.timing.hello_timeout;
        let mut early = Vec::new();
        loop {
            self.drop_commands()?;
            // Checked on every pass: a server that keeps talking must not keep the handshake open.
            if Instant::now() >= deadline {
                return self.too_old(None);
            }
            let line = match conn.read() {
                Read::Closed => return Ok(Err(Outcome::ClosedBeforeHello)),
                Read::Idle => continue,
                Read::Line(line) => line,
            };
            match protocol::parse(&line) {
                Incoming::Message(ServerMessage::HelloOk {
                    version,
                    protocol,
                    capabilities,
                }) => {
                    if version.parse::<Version>().is_ok_and(|v| v >= minimum) {
                        self.emit(Event::Connected {
                            version,
                            protocol,
                            capabilities,
                        })?;
                        return Ok(Ok(early));
                    }
                    return self.too_old(Some(version));
                }
                Incoming::Message(ServerMessage::Error { .. })
                | Incoming::Response(ServerResponse::Error { .. }) => return self.too_old(None),
                Incoming::Message(_) | Incoming::Response(_) => early.push(line),
                Incoming::Ignored => {}
            }
        }
    }

    fn too_old(&self, version: Option<String>) -> Result<Result<Vec<String>, Outcome>, Stop> {
        self.emit(Event::TooOld { version })?;
        Ok(Err(Outcome::TooOld))
    }

    /// Before the handshake is done there is nobody to send to: reject what was queued and notice a dropped link.
    fn drop_commands(&self) -> Result<(), Stop> {
        loop {
            match self.commands.try_recv() {
                Ok(command) => self.reject(&command, "not connected to kanata")?,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => return Err(Stop),
            }
        }
    }

    /// The connected loop: commands out, lines in. Returns when the connection is lost or dropped by us.
    fn serve(&self, conn: &mut Conn, pending: &mut Option<Pending>) -> Result<(), Stop> {
        loop {
            if !self.run_queued(conn, pending)? {
                return Ok(());
            }
            if pending
                .as_ref()
                .is_some_and(|p| Instant::now() >= p.deadline)
            {
                // kanata answers by its own timeout, so this server is stuck. Dropping the connection keeps a late
                // answer from being taken for the next reload's.
                *pending = None;
                self.emit(Event::ReloadDone(ReloadOutcome::Unknown))?;
                return Ok(());
            }
            match conn.read() {
                Read::Closed => return Ok(()),
                Read::Idle => {}
                Read::Line(line) => self.handle_line(&line, pending)?,
            }
        }
    }

    /// Sends every queued command. False when a write failed, which means the connection is lost.
    fn run_queued(&self, conn: &mut Conn, pending: &mut Option<Pending>) -> Result<bool, Stop> {
        loop {
            match self.commands.try_recv() {
                Ok(command) => {
                    if !self.run_command(conn, pending, command)? {
                        return Ok(false);
                    }
                }
                Err(TryRecvError::Empty) => return Ok(true),
                Err(TryRecvError::Disconnected) => return Err(Stop),
            }
        }
    }

    /// Sends one command. False when the write failed, which means the connection is lost.
    fn run_command(
        &self,
        conn: &mut Conn,
        pending: &mut Option<Pending>,
        command: Command,
    ) -> Result<bool, Stop> {
        let message = match command {
            Command::RequestLayerNames => ClientMessage::RequestLayerNames {},
            Command::RequestCurrentLayerName => ClientMessage::RequestCurrentLayerName {},
            Command::RequestCurrentLayerInfo => ClientMessage::RequestCurrentLayerInfo {},
            Command::ChangeLayer { name } => ClientMessage::ChangeLayer { new: name },
            Command::Reload { timeout } => {
                if pending.is_some() {
                    self.emit(Event::ReloadDone(ReloadOutcome::Failed {
                        msg: "a reload is already running".to_owned(),
                    }))?;
                    return Ok(true);
                }
                *pending = Some(Pending {
                    awaiting_status: true,
                    deadline: Instant::now() + timeout + self.timing.reload_grace,
                });
                ClientMessage::Reload {
                    wait: true,
                    timeout_ms: u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
                }
            }
        };
        Ok(conn.write(&message))
    }

    fn handle_line(&self, line: &str, pending: &mut Option<Pending>) -> Result<(), Stop> {
        match protocol::parse(line) {
            Incoming::Message(message) => self.handle_message(message, pending),
            Incoming::Response(ServerResponse::Ok) => {
                if let Some(p) = pending.as_mut() {
                    p.awaiting_status = false;
                }
                Ok(())
            }
            Incoming::Response(ServerResponse::Error { msg }) => {
                if pending.as_ref().is_some_and(|p| p.awaiting_status) {
                    *pending = None;
                    self.emit(Event::ReloadDone(ReloadOutcome::Failed { msg }))
                } else {
                    self.emit(Event::ServerError { msg })
                }
            }
            Incoming::Ignored => Ok(()),
        }
    }

    fn handle_message(
        &self,
        message: ServerMessage,
        pending: &mut Option<Pending>,
    ) -> Result<(), Stop> {
        match message {
            ServerMessage::LayerChange { new } => self.emit(Event::LayerChange { name: new }),
            ServerMessage::LayerNames { names } => self.emit(Event::LayerNames { names }),
            ServerMessage::CurrentLayerName { name } => self.emit(Event::CurrentLayerName { name }),
            ServerMessage::CurrentLayerInfo { name, cfg_text } => {
                self.emit(Event::CurrentLayerInfo { name, cfg_text })
            }
            ServerMessage::ConfigFileReload { new } => {
                self.emit(Event::ConfigFileReload { path: new })
            }
            ServerMessage::Error { msg } => self.emit(Event::ServerError { msg }),
            ServerMessage::ReloadResult { ok, timeout_ms } => {
                // kanata sends a result only to the client that asked, so with no reload waiting this is a stray.
                if pending.take().is_none() {
                    return Ok(());
                }
                let outcome = match (ok, timeout_ms) {
                    (_, Some(_)) => ReloadOutcome::Unknown,
                    (true, None) => ReloadOutcome::Ok,
                    (false, None) => ReloadOutcome::Failed {
                        msg: "kanata could not load the new config and kept the old one".to_owned(),
                    },
                };
                self.emit(Event::ReloadDone(outcome))
            }
            // Late or repeated: the handshake is over.
            ServerMessage::HelloOk { .. } => Ok(()),
        }
    }
}
