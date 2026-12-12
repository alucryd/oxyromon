use super::*;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn test() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(2)))
        .expect(1)
        .mount(&server)
        .await;

    let client = build_http_client(Duration::from_millis(250)).unwrap();
    let error = client.get(server.uri()).send().await.unwrap_err();
    assert!(error.is_timeout(), "{error}");
}
