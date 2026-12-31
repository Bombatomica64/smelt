//! Exercise Python's HTTP client against a loopback server without external traffic.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use crate::build_python_source;
use crate::common::{TempProject, TestResult, ensure_program_prints, ensure_python_agrees};

/// Echo the POST body only when the custom header arrived. A GET exercises
/// the exception chain and never depends on a particular port being free.
fn respond(mut stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut input = BufReader::new(&stream);
    let mut line = String::new();
    input.read_line(&mut line)?;
    let post = line.starts_with("POST ");
    let mut header = false;
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        header |= line.trim().eq_ignore_ascii_case("X-Test: yes");
    }
    if post && header {
        let mut data = [0; 3];
        input.read_exact(&mut data)?;
        stream.write_all(b"HTTP/1.1 201 Created\r\nX-Value: 42\r\nX-Value: 43\r\nContent-Length: 3\r\nConnection: close\r\n\r\n")?;
        stream.write_all(&data)
    } else {
        stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nX-Reason: missing\r\nContent-Length: 4\r\nConnection: close\r\n\r\ngone")
    }
}

/// Both clients share a server. Closing the channel stops it even if a
/// build fails before it sends a request or a parity cache skips a run.
#[test]
fn http_client() -> TestResult {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let address = listener.local_addr()?;
    let source = r#"
import urllib.error
import urllib.request


def describe(error):
    return getattr(error, "reason", None) or type(error).__name__


def consume(reply):
    print((reply.headers.get("X-Reason") or "").lower(), reply.read(1), reply.read(), reply.read())


url = "http://ADDRESS/"
req = urllib.request.Request(url, data=b"bin", headers={"X-Test": "yes"})
print(req.get_method(), req.get_header("X-test"))
with urllib.request.urlopen(req, timeout=3.0) as response:
    print(response.status, response.getcode(), response.getheader("X-value"))
    print(response.headers.get("x-value"), response.headers.get("absent", "default"))
    consume(response)
print(response.read())
try:
    urllib.request.urlopen(urllib.request.Request(url, method="GET"))
except urllib.error.HTTPError as error:
    print(error.code, error.headers.get("X-REASON"), describe(error))
    consume(error)
try:
    raise ValueError("unrelated")
except ValueError as other:
    print(describe(other))
"#
    .replace("ADDRESS", &address.to_string());
    let expected = "POST yes\n201 201 42, 43\n42 default\n b'b' b'in' b''\nb''\n404 missing Not Found\nmissing b'g' b'one' b''\nValueError\n";
    let project = TempProject::new()?;
    build_python_source(&source, project.path())?;
    listener.set_nonblocking(true)?;
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|scope| {
        let server = scope.spawn(move || -> std::io::Result<()> {
            loop {
                match listener.accept() {
                    Ok((stream, _)) => respond(stream)?,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        if !matches!(
                            stopped.recv_timeout(Duration::from_millis(10)),
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                        ) {
                            return Ok(());
                        }
                    }
                    Err(error) => return Err(error),
                }
            }
        });
        let result = ensure_python_agrees(&source, expected, "HTTP client")
            .and_then(|()| ensure_program_prints(project.path(), expected, "HTTP client"));
        drop(stop);
        server.join().map_err(|_panic| "HTTP server panicked")??;
        result
    })
}
