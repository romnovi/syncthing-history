use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    process::ExitCode,
    time::Duration,
};
use syncthing_history::{
    config::{Config, listen_addr},
    http,
    store::Store,
};

fn main() -> ExitCode {
    let env = |key: &str| std::env::var(key).ok();
    let result = match std::env::args().nth(1).as_deref() {
        None => listen_addr(&env).and_then(|addr| serve(addr, Config::from_env(&env)?)),
        Some("healthcheck") => listen_addr(&env).and_then(healthcheck),
        Some(other) => Err(format!("unknown command {other:?}; the only command is healthcheck")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn serve(addr: SocketAddr, config: Config) -> Result<(), String> {
    // One thread serves requests; a few more are started on demand for disk access.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(4)
        .build()
        .map_err(|e| e.to_string())?;
    let listener = TcpListener::bind(addr).map_err(|e| format!("cannot listen on {addr}: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::from_std(listener).map_err(|e| e.to_string())?;
        println!(
            "syncthing-history {} on http://{}, time zone {}",
            env!("CARGO_PKG_VERSION"),
            listener.local_addr().unwrap_or(addr),
            config.tz_name
        );
        let store = Store::new(config);
        http::refresh(&store, true);
        // Nothing is ever written, so stopping at once is safe.
        tokio::select! {
            result = axum::serve(listener, http::router(store)) => result.map_err(|e| e.to_string()),
            result = stop_signal() => match result {
                Ok(()) => std::process::exit(0),
                Err(e) => Err(format!("cannot wait for stop signals: {e}")),
            },
        }
    })
}

/// The process is PID 1 in its container, where SIGTERM is ignored by default.
async fn stop_signal() -> std::io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut term = signal(SignalKind::terminate())?;
    let mut int = signal(SignalKind::interrupt())?;
    tokio::select! {
        _ = term.recv() => {}
        _ = int.recv() => {}
    }
    Ok(())
}

/// Used by the container health check, as the image has no shell or curl.
fn healthcheck(mut addr: SocketAddr) -> Result<(), String> {
    if addr.ip().is_unspecified() {
        addr.set_ip(Ipv4Addr::LOCALHOST.into());
    }
    let request = || -> std::io::Result<String> {
        let limit = Duration::from_secs(3);
        let mut stream = TcpStream::connect_timeout(&addr, limit)?;
        stream.set_read_timeout(Some(limit))?;
        stream.write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    };
    match request() {
        Ok(answer) if answer.starts_with("HTTP/1.1 200") => Ok(()),
        Ok(_) => Err("unexpected answer".into()),
        Err(e) => Err(e.to_string()),
    }
}
