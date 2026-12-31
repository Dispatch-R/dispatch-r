//! Sends requests to the real server program, as a browser does.

use dispatchrr_inventory::ItemList;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

use crate::server::{LONGEST_WAIT, Server, TestResult};

/// Returns the port of the server. Call this function before you wait for
/// another line of the log. The server prints its address before it reads the
/// layout.
pub async fn port(server: &mut Server) -> TestResult<u16> {
    let prefix = "http://trains.example:";
    let line = server.wait_for(prefix).await?;
    let (_, end) = line.split_once(prefix).ok_or("the address is missing")?;
    let (port, _) = end.split_once(' ').ok_or("the port is missing")?;
    Ok(port.parse()?)
}

/// Sends a request, and returns the whole answer. `line` has the method and the
/// path, such as `GET /`.
pub async fn send(port: u16, line: &str, host: &str, body: &str) -> TestResult<String> {
    let length = body.len();
    let request = format!(
        "{line} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n\
         Content-Type: application/json\r\nContent-Length: {length}\r\n\
         Connection: close\r\n\r\n{body}"
    );
    send_lines(port, &request).await
}

/// Sends the exact text of a request, and returns the whole answer.
pub async fn send_lines(port: u16, request: &str) -> TestResult<String> {
    let mut browser = TcpStream::connect(("127.0.0.1", port)).await?;
    browser.write_all(request.as_bytes()).await?;
    let mut answer = String::new();
    timeout(LONGEST_WAIT, browser.read_to_string(&mut answer)).await??;
    Ok(answer)
}

/// Returns the list of cars and locomotives.
pub async fn item_list(port: u16) -> TestResult<ItemList> {
    let answer = send(port, "GET /api/v0/equipment/items", "trains.example", "").await?;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    let (_, json) = answer.split_once("\r\n\r\n").ok_or("the list is missing")?;
    Ok(serde_json::from_str(json)?)
}

/// Waits until the server has given the layout and every item an ID. Then
/// returns the list.
#[expect(
    clippy::disallowed_methods,
    reason = "the server does not tell the browser when the list has the IDs"
)]
pub async fn list_with_ids(port: u16) -> TestResult<ItemList> {
    let wait = async {
        loop {
            let list = item_list(port).await?;

            if list.layout.is_some() {
                return Ok(list);
            }

            sleep(LONGEST_WAIT / 100).await;
        }
    };
    // The server reads the layout again after ten seconds.
    timeout(LONGEST_WAIT * 2, wait).await?
}
