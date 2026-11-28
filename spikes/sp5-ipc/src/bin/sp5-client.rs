//! SP-5 prototype client: simulates kairo-app talking to kairo-core.
//!
//! Commands:
//!   bench [N]    N ping round trips (default 10000), prints latency percentiles
//!   status       prints daemon status (shows indexing continues between clients)
//!   bad-token    connects with a wrong token; must be rejected
//!   squat        tries to create the daemon's pipe name; must fail (anti-squatting)
//!   flood        sends an oversized frame header; daemon must drop the connection

#[cfg(not(windows))]
fn main() {
    eprintln!("SP-5 client is Windows-only.");
}

#[cfg(windows)]
#[tokio::main]
async fn main() -> std::io::Result<()> {
    imp::run().await
}

#[cfg(windows)]
mod imp {
    use sp5_ipc::win::pipe_name;
    use sp5_ipc::*;
    use std::time::Instant;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, ServerOptions};

    async fn connect(token: &str) -> std::io::Result<(NamedPipeClient, Response)> {
        let mut pipe = ClientOptions::new().open(pipe_name()?)?;
        write_frame(
            &mut pipe,
            &Request::Hello {
                token: token.into(),
                protocol: PROTOCOL_VERSION,
            },
        )
        .await?;
        let resp: Response = read_frame(&mut pipe).await?;
        Ok((pipe, resp))
    }

    fn real_token() -> std::io::Result<String> {
        std::fs::read_to_string(token_path())
    }

    pub async fn run() -> std::io::Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let cmd = args.first().map(String::as_str).unwrap_or("bench");

        match cmd {
            "bench" => {
                let n: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10_000);
                let t0 = Instant::now();
                let (mut pipe, welcome) = connect(&real_token()?).await?;
                let connect_us = t0.elapsed().as_micros();
                assert!(
                    matches!(welcome, Response::Welcome { .. }),
                    "handshake failed: {welcome:?}"
                );

                // warm-up
                for seq in 0..200u64 {
                    write_frame(&mut pipe, &Request::Ping { seq }).await?;
                    let _: Response = read_frame(&mut pipe).await?;
                }
                let mut lat = Vec::with_capacity(n);
                for seq in 0..n as u64 {
                    let t = Instant::now();
                    write_frame(&mut pipe, &Request::Ping { seq }).await?;
                    match read_frame::<_, Response>(&mut pipe).await? {
                        Response::Pong { seq: s } if s == seq => {}
                        other => panic!("unexpected reply: {other:?}"),
                    }
                    lat.push(t.elapsed().as_secs_f64() * 1e6);
                }
                lat.sort_by(|a, b| a.total_cmp(b));
                let p = |q: f64| lat[((lat.len() as f64 * q) as usize).min(lat.len() - 1)];
                println!("connect+handshake: {connect_us} us");
                println!(
                    "round trip over {n}: p50 {:.1} us | p95 {:.1} us | p99 {:.1} us | max {:.1} us",
                    p(0.50),
                    p(0.95),
                    p(0.99),
                    lat[lat.len() - 1]
                );
            }
            "status" => {
                let (mut pipe, _) = connect(&real_token()?).await?;
                write_frame(&mut pipe, &Request::Status).await?;
                let s: Response = read_frame(&mut pipe).await?;
                println!("{}", serde_json::to_string(&s).unwrap_or_default());
            }
            "bad-token" => match connect("0000-not-the-token").await {
                Ok((_, Response::Error { code, .. })) => {
                    println!("PASS: rejected with code={code}")
                }
                Ok((_, other)) => println!("FAIL: accepted bad token: {other:?}"),
                Err(e) => println!("PASS: connection refused/closed ({e})"),
            },
            "squat" => match ServerOptions::new()
                .first_pipe_instance(true)
                .create(pipe_name()?)
            {
                Ok(_) => println!("FAIL: was able to create the daemon's pipe name"),
                Err(e) => println!("PASS: cannot squat pipe name ({e})"),
            },
            "flood" => {
                let mut pipe = ClientOptions::new().open(pipe_name()?)?;
                // Claim a 4 GB frame; the daemon must refuse without allocating it.
                pipe.write_all(&u32::MAX.to_le_bytes()).await?;
                pipe.flush().await?;
                let mut buf = [0u8; 1];
                match tokio::time::timeout(std::time::Duration::from_secs(3), pipe.read(&mut buf))
                    .await
                {
                    Ok(Ok(0)) | Ok(Err(_)) => println!("PASS: daemon dropped oversized frame"),
                    Ok(Ok(_)) => println!("FAIL: daemon replied to oversized frame"),
                    Err(_) => println!("FAIL: daemon kept connection open"),
                }
            }
            other => eprintln!("unknown command: {other}"),
        }
        Ok(())
    }
}
