//! Developer-only executable for the experimental Bun diagnostic protocol.
//! Not registered with Tauri, not an IPC endpoint, not bundled.
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

const REQUEST: &[u8] =
    b"{\"id\":\"native-probe\",\"version\":1,\"method\":\"diagnostic.version\"}\n";
const LIMIT: usize = 4096;
const DEADLINE: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Process,
    Timeout,
    OutputLimit,
    InvalidReply,
    Exit,
    Cleanup,
}

async fn read_bounded(stream: impl AsyncRead + Unpin) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    stream
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| Failure::Process)?;
    if bytes.len() > LIMIT {
        return Err(Failure::OutputLimit);
    }
    Ok(bytes)
}

fn validate_reply(bytes: &[u8]) -> Result<(), Failure> {
    if bytes.len() > LIMIT || !bytes.ends_with(b"\n") {
        return Err(Failure::InvalidReply);
    }
    let line = &bytes[..bytes.len() - 1];
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    if line.contains(&b'\n') || line.contains(&b'\r') {
        return Err(Failure::InvalidReply);
    }
    let value: serde_json::Value =
        serde_json::from_slice(line).map_err(|_| Failure::InvalidReply)?;
    let expected = serde_json::json!({
        "id": "native-probe",
        "ok": true,
        "result": { "protocol": 1, "runtime": "bun" },
    });
    if value != expected {
        return Err(Failure::InvalidReply);
    }
    Ok(())
}

async fn probe(binary: &Path) -> Result<(), Failure> {
    let binary = binary.canonicalize().map_err(|_| Failure::Process)?;
    if !binary.is_file() {
        return Err(Failure::Process);
    }
    let mut command = Command::new(&binary);
    command
        .current_dir(binary.parent().ok_or(Failure::Process)?)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // Windows process startup may need these OS paths. No application tokens,
    // shell credentials, or inherited environment are passed to the probe.
    for key in ["SystemRoot", "WINDIR"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    let mut child = command.spawn().map_err(|_| Failure::Process)?;
    let mut stdin = child.stdin.take().ok_or(Failure::Process)?;
    let stdout = child.stdout.take().ok_or(Failure::Process)?;
    let stderr = child.stderr.take().ok_or(Failure::Process)?;
    let result = tokio::time::timeout(DEADLINE, async {
        let write = async move {
            stdin
                .write_all(REQUEST)
                .await
                .map_err(|_| Failure::Process)?;
            stdin.shutdown().await.map_err(|_| Failure::Process)?;
            Ok::<(), Failure>(())
        };
        let wait = async { child.wait().await.map_err(|_| Failure::Process) };
        let (_, stdout, stderr, status) =
            tokio::try_join!(write, read_bounded(stdout), read_bounded(stderr), wait)?;
        if !status.success() {
            return Err(Failure::Exit);
        }
        if !stderr.is_empty() {
            return Err(Failure::InvalidReply);
        }
        validate_reply(&stdout)
    })
    .await
    .unwrap_or(Err(Failure::Timeout));

    // Reap the directly launched child even on timeout/protocol failure.
    // This is not a process-tree sandbox: a future plugin could spawn children.
    if result.is_err() {
        let cleanup = tokio::time::timeout(Duration::from_secs(2), async {
            if child.try_wait()?.is_none() {
                child.start_kill()?;
            }
            child.wait().await?;
            Ok::<(), io::Error>(())
        })
        .await;
        if !matches!(cleanup, Ok(Ok(()))) {
            return Err(Failure::Cleanup);
        }
    }
    result
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut args = std::env::args_os().skip(1);
    let Some(binary) = args.next() else {
        eprintln!("Usage: sidecar_probe <compiled diagnostic executable>");
        std::process::exit(2);
    };
    if args.next().is_some() {
        eprintln!("Unexpected arguments");
        std::process::exit(2);
    }
    match probe(Path::new(&binary)).await {
        Ok(()) => println!("Native sidecar diagnostic validated."),
        Err(error) => {
            eprintln!("Native sidecar diagnostic failed: {error:?}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const VALID: &[u8] =
        b"{\"id\":\"native-probe\",\"ok\":true,\"result\":{\"protocol\":1,\"runtime\":\"bun\"}}\n";

    #[test]
    fn exact_single_reply_required() {
        assert_eq!(validate_reply(VALID), Ok(()));
        assert_eq!(
            validate_reply(&VALID[..VALID.len() - 1]),
            Err(Failure::InvalidReply)
        );
        let duplicate = [VALID, VALID].concat();
        assert_eq!(validate_reply(&duplicate), Err(Failure::InvalidReply));
        assert_eq!(validate_reply(b"null\n"), Err(Failure::InvalidReply));
        assert_eq!(
            validate_reply(
                b"{\"id\":\"wrong\",\"ok\":true,\"result\":{\"protocol\":1,\"runtime\":\"bun\"}}\n"
            ),
            Err(Failure::InvalidReply)
        );
    }

    #[tokio::test]
    async fn output_limit_checked_while_reading() {
        let exact = vec![0u8; LIMIT];
        assert_eq!(read_bounded(exact.as_slice()).await, Ok(exact));
        let oversized = vec![0u8; LIMIT + 1];
        assert_eq!(
            read_bounded(oversized.as_slice()).await,
            Err(Failure::OutputLimit)
        );
    }
}
