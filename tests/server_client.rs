use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

use open62541::{ClientBuilder, Server, ServerBuilder, ua};
use open62541_sys::UA_NS0ID_SERVER_SERVERSTATUS_BUILDINFO_PRODUCTNAME;

#[derive(Debug)]
enum ClientStrategy {
    Disconnect,
    Drop,
}

/// Server that is running in background thread.
struct RunningServer {
    server: Server,
    running: Arc<AtomicBool>,
    background_thread: JoinHandle<()>,
}

impl RunningServer {
    /// Runs server in background thread, listening on random port.
    fn start(builder: ServerBuilder) -> Self {
        let (server, runner) = builder.server_urls(&["opc.tcp://127.0.0.1:0"]).build();

        let running = Arc::new(AtomicBool::new(true));
        let background_thread = thread::spawn({
            let running = Arc::clone(&running);
            move || {
                runner
                    .run_until_cancelled(|| !running.load(Ordering::Relaxed))
                    .expect("run server");
            }
        });

        Self {
            server,
            running,
            background_thread,
        }
    }

    /// Waits for discovery URL (after start-up).
    fn discovery_url(&self) -> String {
        self.server
            .discovery_urls()
            .expect("get discovery URLs")
            .as_slice()
            .first()
            .expect("get discovery URL")
            .as_str()
            .expect("valid discovery URL")
            .to_owned()
    }

    /// Shuts down server and waits for background thread to finish.
    fn shut_down(self) {
        self.running.store(false, Ordering::Relaxed);
        self.background_thread.join().unwrap();
    }
}

// This mirrors test `create_and_destroy_client()` in `open62541-sys`.
#[test]
fn create_and_destroy_client() {
    // This does not actually connect to anything.
    let _client = ua::Client::default();
}

// This mirrors test `open_server_and_connect()` in `open62541-sys`.
async fn open_server_and_connect(client_strategy: ClientStrategy) {
    let server = RunningServer::start(ServerBuilder::default());

    // Connect to given URL.
    let client = ClientBuilder::default()
        .connect(&server.discovery_url())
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

    server.shut_down();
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
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn open_server_and_connect_drop_client_local_set_multi_thread() {
    tokio::task::LocalSet::new()
        .run_until(open_server_and_connect(ClientStrategy::Drop))
        .await;
}

// The client certificate does not include the client's application URI. The server must accept this
// when certificate verification has been disabled.
#[cfg(feature = "mbedtls")]
#[test]
fn accept_all_ignores_application_uri_mismatch() {
    use std::time::Duration;

    use open62541::{Certificate, DEFAULT_PORT_NUMBER, PrivateKey};

    let builder = ServerBuilder::default_with_security_policies(
        DEFAULT_PORT_NUMBER,
        &Certificate::from_bytes(include_bytes!("../examples/server_certificate.pem")),
        &PrivateKey::from_bytes(include_bytes!("../examples/server_private_key.pem")),
    )
    .expect("create server builder")
    .accept_all();
    let server = RunningServer::start(builder);

    let result = ClientBuilder::default_encryption(
        &Certificate::from_bytes(include_bytes!("../examples/client_certificate.pem")),
        &PrivateKey::from_bytes(include_bytes!("../examples/client_private_key.pem")),
    )
    .expect("create client builder")
    .security_mode(ua::MessageSecurityMode::SIGNANDENCRYPT)
    .accept_all()
    // The handshake with 4096-bit RSA keys is slow in unoptimized builds of Mbed TLS, in particular
    // on Windows on ARM where it falls back to 32-bit arithmetic. The default timeout of 5 seconds
    // may be too short there, which can be reported as `BadSecureChannelClosed`.
    .timeout(Duration::from_secs(60))
    .connect(&server.discovery_url());

    // Shut down server before checking the result.
    let result = result.map(open62541::Client::disconnect);
    server.shut_down();

    result.expect("connect client");
}
