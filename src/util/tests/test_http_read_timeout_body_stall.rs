use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

#[tokio::test]
async fn test() {
    // wiremock sends a body in one piece, so serve this one by hand: half the
    // body, then a stall longer than the read timeout.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let _ = stream.read(&mut request).unwrap();
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\nhalf")
            .unwrap();
        thread::sleep(Duration::from_secs(2));
    });

    let client = build_http_client(Duration::from_millis(500)).unwrap();
    let response = client
        .get(format!("http://{address}"))
        .send()
        .await
        .unwrap();
    let error = response.bytes().await.unwrap_err();
    assert!(error.is_timeout(), "{error}");
}
