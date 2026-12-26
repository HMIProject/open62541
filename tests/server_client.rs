use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use open62541::{ClientBuilder, ServerBuilder, ua};
use open62541_sys::UA_NS0ID_SERVER_SERVERSTATUS_BUILDINFO_PRODUCTNAME;

#[derive(Debug)]
enum ClientStrategy {
    Disconnect,
    Drop,
}

// This mirrors test `create_and_destroy_client()` in `open62541-sys`.
#[test]
fn create_and_destroy_client() {
    // This does not actually connect to anything.
    let _client = ua::Client::default();
}

// This mirrors test `open_server_and_connect()` in `open62541-sys`.
async fn open_server_and_connect(client_strategy: ClientStrategy) {
    // Initialize new server listening on random port.
    let (server, runner) = ServerBuilder::default()
        .server_urls(&["opc.tcp://127.0.0.1:0"])
        .build();

    // Run server in background thread, iterating event loop.
    let running = Arc::new(AtomicBool::new(true));
    let background_thread = thread::spawn({
        let running = Arc::clone(&running);
        move || {
            runner
                .run_until_cancelled(|| !running.load(Ordering::Relaxed))
                .expect("run server");
        }
    });

    // In main thread, wait for discovery URL (after start-up).
    let discovery_urls = server.discovery_urls().expect("get discovery URLs");
    let discovery_url = discovery_urls
        .as_slice()
        .first()
        .expect("get discovery URL")
        .as_str()
        .expect("valid discovery URL");

    // Connect to given URL.
    let client = ClientBuilder::default()
        .connect(discovery_url)
        .expect("connect client")
        .into_async();

    let value = client
        .read_value(&ua::NodeId::ns0(
            UA_NS0ID_SERVER_SERVERSTATUS_BUILDINFO_PRODUCTNAME,
        ))
        .await
        .expect("read value");

    let value: ua::String = value
        .into_value()
        .expect("has value")
        .into_scalar()
        .expect("has string value");

    assert!(
        value
            .as_str()
            .expect("is valid string")
            .contains("open62541 OPC UA Server")
    );

    // Disconnect or drop the client.
    match client_strategy {
        ClientStrategy::Disconnect => {
            client.disconnect().await;
        }
        ClientStrategy::Drop => {
            drop(client);
        }
    }

    // Shut down server.
    running.store(false, Ordering::Relaxed);
    background_thread.join().unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn open_server_and_connect_disconnect_client_current_thread() {
    open_server_and_connect(ClientStrategy::Disconnect).await;
}

#[tokio::test(flavor = "current_thread")]
async fn open_server_and_connect_drop_client_current_thread() {
    open_server_and_connect(ClientStrategy::Drop).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn open_server_and_connect_disconnect_client_multi_thread() {
    open_server_and_connect(ClientStrategy::Disconnect).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn open_server_and_connect_drop_client_multi_thread() {
    open_server_and_connect(ClientStrategy::Drop).await;
}

// Dropping the client must not panic inside of `LocalSet`, where `tokio::task::block_in_place()` is
// not allowed, even though the runtime itself is multi-threaded.
#[test]
fn open_server_and_connect_drop_client_local_set_multi_thread() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("build runtime");

    tokio::task::LocalSet::new().block_on(&rt, open_server_and_connect(ClientStrategy::Drop));
}

// The client certificate does not include the client's application URI. The server must accept this
// when certificate verification has been disabled.
#[cfg(feature = "mbedtls")]
#[test]
fn accept_all_ignores_application_uri_mismatch() {
    use open62541::{Certificate, DEFAULT_PORT_NUMBER, PrivateKey};

    let (server, runner) = ServerBuilder::default_with_security_policies(
        DEFAULT_PORT_NUMBER,
        &Certificate::from_bytes(include_bytes!("../examples/server_certificate.pem")),
        &PrivateKey::from_bytes(include_bytes!("../examples/server_private_key.pem")),
    )
    .expect("create server builder")
    .server_urls(&["opc.tcp://127.0.0.1:0"])
    .accept_all()
    .build();

    let running = Arc::new(AtomicBool::new(true));
    let background_thread = thread::spawn({
        let running = Arc::clone(&running);
        move || {
            runner
                .run_until_cancelled(|| !running.load(Ordering::Relaxed))
                .expect("run server");
        }
    });

    let discovery_urls = server.discovery_urls().expect("get discovery URLs");
    let discovery_url = discovery_urls
        .as_slice()
        .first()
        .expect("get discovery URL")
        .as_str()
        .expect("valid discovery URL");

    let result = ClientBuilder::default_encryption(
        &Certificate::from_bytes(include_bytes!("../examples/client_certificate.pem")),
        &PrivateKey::from_bytes(include_bytes!("../examples/client_private_key.pem")),
    )
    .expect("create client builder")
    .security_mode(ua::MessageSecurityMode::SIGNANDENCRYPT)
    .accept_all()
    .connect(discovery_url);

    // Shut down server before checking the result.
    let result = result.map(open62541::Client::disconnect);
    running.store(false, Ordering::Relaxed);
    background_thread.join().unwrap();

    result.expect("connect client");
}
