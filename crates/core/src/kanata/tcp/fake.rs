//! A fake kanata for tests: a listener on 127.0.0.1 that runs a script per accepted connection and replays the
//! fixtures in `crates/core/tests/fixtures/tcp` (serialised from upstream's own protocol types, see docs/testing.md).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::Duration;

macro_rules! fixtures {
    ($($name:literal),* $(,)?) => {
        /// The fixture's text (one JSON line, newline included).
        ///
        /// # Panics
        /// On a name that is not a fixture.
        pub fn fixture(name: &str) -> &'static str {
            match name {
                $($name => include_str!(concat!("../../../tests/fixtures/tcp/", $name, ".jsonl")),)*
                _ => panic!("no fixture named {name}"),
            }
        }
    };
}

fixtures!(
    "layer_change_base",
    "layer_change_nav",
    "layer_names",
    "current_layer_name",
    "current_layer_info",
    "config_file_reload",
    "error",
    "hello_ok",
    "hello_ok_old",
    "reload_result_ok",
    "reload_result_failed",
    "reload_result_timeout",
    "hold_activated",
    "message_push",
    "status_ok",
    "status_error",
    "deserialize_error",
    "client_hello",
    "client_request_layer_names",
    "client_request_current_layer_name",
    "client_request_current_layer_info",
    "client_change_layer",
    "client_reload",
);

/// How long a script waits for the client before it gives up, so a broken test ends instead of hanging.
const SCRIPT_WAIT: Duration = Duration::from_secs(3);

/// One accepted connection, as the script sees it.
pub struct Conn {
    /// 0 for the first connection the fake accepted, 1 for the next, and so on.
    pub index: usize,
    reader: BufReader<TcpStream>,
    received: Arc<Mutex<Vec<String>>>,
}

impl Conn {
    /// Sends a fixture.
    pub fn send(&mut self, name: &str) {
        self.send_raw(fixture(name));
    }

    /// Sends text as it is (add the newline yourself).
    pub fn send_raw(&mut self, text: &str) {
        // A client that has gone is the test's business, not an error here.
        let _ = self.reader.get_mut().write_all(text.as_bytes());
    }

    /// Reads one line the client sent (without the newline), or None when it closed or sent nothing in time.
    ///
    /// # Panics
    /// When another script panicked while holding the log of received lines.
    pub fn recv(&mut self) -> Option<String> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(n) if n > 0 => {
                let line = line.trim_end().to_owned();
                self.received.lock().unwrap().push(line.clone());
                Some(line)
            }
            _ => None,
        }
    }

    /// What kanata does on connect: pushes the layer, then answers the client's `Hello`.
    ///
    /// # Panics
    /// When the client's first line is not `Hello`.
    pub fn handshake(&mut self) {
        self.send("layer_change_base");
        assert_eq!(
            self.recv().as_deref(),
            Some(fixture("client_hello").trim_end())
        );
        self.send("hello_ok");
    }

    /// Keeps the connection open until the client closes it.
    pub fn hold(&mut self) {
        while self.recv().is_some() {}
    }
}

/// Ports reserved by [`Fake::unused_addr`], kept until a fake starts on them or the process ends.
static RESERVED: LazyLock<Mutex<HashMap<SocketAddr, OwnedFd>>> = LazyLock::new(Mutex::default);

/// The fake server. It accepts connections one at a time and runs the script on each; dropping it stops it.
pub struct Fake {
    pub addr: SocketAddr,
    received: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Fake {
    /// Listens on a free port of 127.0.0.1.
    ///
    /// # Panics
    /// When no port can be bound.
    pub fn start(script: impl Fn(&mut Conn) + Send + 'static) -> Self {
        Self::start_on("127.0.0.1:0".parse().expect("a valid address"), script)
    }

    /// Listens on `addr` (see [`Fake::unused_addr`]).
    ///
    /// # Panics
    /// When `addr` cannot be bound, or its reserved socket cannot listen.
    pub fn start_on(addr: SocketAddr, script: impl Fn(&mut Conn) + Send + 'static) -> Self {
        let reserved = RESERVED.lock().unwrap().remove(&addr);
        let listener = match reserved {
            Some(socket) => {
                rustix::net::listen(&socket, 16).expect("the reserved port listens");
                TcpListener::from(socket)
            }
            None => TcpListener::bind(addr).expect("the fake binds"),
        };
        listener
            .set_nonblocking(true)
            .expect("non-blocking listener");
        let addr = listener.local_addr().expect("a local address");
        let received = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (log, flag) = (received.clone(), stop.clone());
        thread::spawn(move || {
            let mut index = 0;
            while !flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        stream.set_nonblocking(false).expect("blocking stream");
                        stream
                            .set_read_timeout(Some(SCRIPT_WAIT))
                            .expect("read timeout");
                        let mut conn = Conn {
                            index,
                            reader: BufReader::new(stream),
                            received: log.clone(),
                        };
                        script(&mut conn);
                        index += 1;
                    }
                    Err(_) => thread::sleep(Duration::from_millis(2)),
                }
            }
        });
        Self {
            addr,
            received,
            stop,
        }
    }

    /// An address nothing listens on, so a connect is refused until a fake starts there. The port stays reserved by a
    /// socket that is bound but not listening (a connect to it is refused all the same), so neither another test nor
    /// the kernel's choice of a source port can take it, and [`Fake::start_on`] listens on that very socket.
    ///
    /// # Panics
    /// When no port can be bound.
    #[must_use]
    pub fn unused_addr() -> SocketAddr {
        let socket = rustix::net::socket(
            rustix::net::AddressFamily::INET,
            rustix::net::SocketType::STREAM,
            None,
        )
        .expect("a socket");
        let any: SocketAddr = "127.0.0.1:0".parse().expect("a valid address");
        rustix::net::bind(&socket, &any).expect("a free port");
        let addr = rustix::net::getsockname(&socket)
            .ok()
            .and_then(|a| SocketAddr::try_from(a).ok())
            .expect("a local address");
        RESERVED.lock().unwrap().insert(addr, socket);
        addr
    }

    /// Every line the clients sent so far, over all connections.
    ///
    /// # Panics
    /// When a script panicked while holding the log.
    #[must_use]
    pub fn received(&self) -> Vec<String> {
        self.received.lock().unwrap().clone()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
