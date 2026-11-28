//! SP-5 prototype daemon: simulates kairo-core.
//!
//! - Background "indexing" task that keeps running no matter which clients connect
//! - Named pipe with a user-only DACL, remote clients rejected, anti-squatting
//!   (first_pipe_instance), per-session token handshake, frame size limits
//! - Opens NO TCP sockets

#[cfg(not(windows))]
fn main() {
    eprintln!("SP-5 daemon is Windows-only (Unix socket variant comes with macOS work).");
}

#[cfg(windows)]
#[tokio::main]
async fn main() -> std::io::Result<()> {
    imp::run().await
}

#[cfg(windows)]
mod imp {
    #![allow(unsafe_code)]

    use sp5_ipc::win::{client_pid, pipe_name, UserOnlySecurity};
    use sp5_ipc::*;
    use std::os::windows::io::AsRawHandle;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

    struct State {
        token: String,
        started: Instant,
        indexed: AtomicU64,
        clients_served: AtomicU64,
    }

    pub async fn run() -> std::io::Result<()> {
        let name = pipe_name()?;
        let token = new_token()?;
        std::fs::create_dir_all(data_dir())?;
        // Lock the data dir to user + SYSTEM BEFORE writing anything sensitive.
        sp5_ipc::win::restrict_dir_to_user(&data_dir())?;
        let _ = std::fs::remove_file(token_path());
        std::fs::write(token_path(), &token)?;

        let state = Arc::new(State {
            token,
            started: Instant::now(),
            indexed: AtomicU64::new(0),
            clients_served: AtomicU64::new(0),
        });

        // Simulated background indexing: independent of any UI/client.
        let bg = state.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(10));
            loop {
                tick.tick().await;
                bg.indexed.fetch_add(1, Ordering::Relaxed);
            }
        });

        let mut sec = UserOnlySecurity::new()?;
        // SAFETY: sec outlives each create call; attributes are copied by the kernel.
        let mut server = unsafe {
            ServerOptions::new()
                .first_pipe_instance(true) // fail if someone else already owns this name
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(&name, sec.as_raw())?
        };
        println!("sp5-daemon pid={} listening on {name}", std::process::id());
        println!("token file: {}", token_path().display());

        loop {
            tokio::select! {
                res = server.connect() => {
                    res?;
                    let connected = server;
                    // SAFETY: same as above.
                    server = unsafe {
                        ServerOptions::new()
                            .reject_remote_clients(true)
                            .create_with_security_attributes_raw(&name, sec.as_raw())?
                    };
                    let st = state.clone();
                    tokio::spawn(async move {
                        if let Err(e) = handle(connected, st).await {
                            if e.kind() != std::io::ErrorKind::UnexpectedEof {
                                eprintln!("client error: {e}");
                            }
                        }
                    });
                }
                _ = tokio::signal::ctrl_c() => {
                    println!("shutting down");
                    let _ = std::fs::remove_file(token_path());
                    return Ok(());
                }
            }
        }
    }

    async fn handle(mut pipe: NamedPipeServer, st: Arc<State>) -> std::io::Result<()> {
        let pid = client_pid(pipe.as_raw_handle());

        // Handshake must complete quickly, or the connection is dropped.
        let first: Request = tokio::time::timeout(Duration::from_secs(2), read_frame(&mut pipe))
            .await
            .map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::TimedOut, "handshake timeout")
            })??;
        match first {
            Request::Hello { token, protocol }
                if protocol == PROTOCOL_VERSION && ct_eq(token.as_bytes(), st.token.as_bytes()) =>
            {
                write_frame(
                    &mut pipe,
                    &Response::Welcome {
                        server_version: env!("CARGO_PKG_VERSION").into(),
                    },
                )
                .await?;
            }
            _ => {
                eprintln!("rejected client pid={pid:?}: bad handshake");
                write_frame(
                    &mut pipe,
                    &Response::Error {
                        code: "unauthorized".into(),
                        message: "bad token or protocol".into(),
                    },
                )
                .await?;
                return Ok(());
            }
        }
        st.clients_served.fetch_add(1, Ordering::Relaxed);

        loop {
            let req: Request = read_frame(&mut pipe).await?;
            let resp = match req {
                Request::Ping { seq } => Response::Pong { seq },
                Request::Status => Response::Status {
                    indexed: st.indexed.load(Ordering::Relaxed),
                    uptime_ms: st.started.elapsed().as_millis() as u64,
                    clients_served: st.clients_served.load(Ordering::Relaxed),
                    daemon_pid: std::process::id(),
                },
                Request::Hello { .. } => Response::Error {
                    code: "protocol".into(),
                    message: "already authenticated".into(),
                },
            };
            write_frame(&mut pipe, &resp).await?;
        }
    }
}
