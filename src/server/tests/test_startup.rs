use super::*;
use crate::test_support::TestEnv;

/// A free loopback port binds, and its address is the URL to open.
#[tokio::test]
async fn test_loopback() {
    for (address, prefix) in [("127.0.0.1", "http://127.0.0.1:"), ("localhost", "http://")] {
        let listener = listen(address, 0).await.unwrap();
        let bound = listener.local_addr().unwrap();
        assert!(bound.ip().is_loopback());
        assert!(local_url(bound).starts_with(prefix));
    }
}

/// A taken port is an error naming the address and another port, not a panic.
#[tokio::test]
async fn test_occupied_port() {
    // given
    let env = TestEnv::new().await;
    let taken = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let matches = subcommand().get_matches_from(["server", "--port", &port]);

    // when
    let error = main(env.pool.clone(), &matches).await.unwrap_err();

    // then
    let message = format!("{error:#}");
    assert!(message.contains("127.0.0.1"), "{message}");
    assert!(message.contains(&port), "{message}");
    assert!(message.contains("oxyromon server --port"), "{message}");
    let cause = error.root_cause().downcast_ref::<std::io::Error>();
    assert_eq!(cause.unwrap().kind(), ErrorKind::AddrInUse);
}

/// A wildcard address is not one a browser can open.
#[test]
fn test_local_url() {
    for (address, url) in [
        ("127.0.0.1:8000", "http://127.0.0.1:8000"),
        ("0.0.0.0:8000", "http://127.0.0.1:8000"),
        ("[::]:8000", "http://[::1]:8000"),
        ("[::1]:8001", "http://[::1]:8001"),
        ("192.168.1.2:8000", "http://192.168.1.2:8000"),
    ] {
        assert_eq!(local_url(address.parse().unwrap()), url);
    }
}
