use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use mailbackup_core::S3Config;
use mailbackup_runtime::s3::S3Mirror;

type Objects = Arc<Mutex<HashMap<String, Vec<u8>>>>;

async fn read_until_headers(socket: &mut TcpStream) -> Vec<u8> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let read = socket.read(&mut chunk).await.expect("read");
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    buffer
}

async fn handler(mut socket: TcpStream, objects: Objects) {
    let request = read_until_headers(&mut socket).await;
    let text = String::from_utf8_lossy(&request).to_string();
    let mut lines = text.split("\r\n");
    let first = lines.next().unwrap_or_default();
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts
        .next()
        .unwrap_or_default()
        .trim_start_matches('/')
        .to_string();
    let mut content_length = 0_usize;
    for line in lines {
        if let Some(value) = line.strip_prefix("content-length:") {
            content_length = value.trim().parse().unwrap_or(0);
        }
    }
    let body_start = request
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|position| position + 4)
        .unwrap_or(request.len());
    let mut body = request[body_start..].to_vec();
    while body.len() < content_length {
        let mut chunk = vec![0_u8; content_length - body.len()];
        let read = socket.read(&mut chunk).await.expect("body");
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }

    match method.as_str() {
        "PUT" => {
            objects.lock().expect("objects").insert(path, body);
            let _ = socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nETag: \"mock\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
        }
        "GET" => {
            let data = objects
                .lock()
                .expect("objects")
                .get(&path)
                .cloned()
                .unwrap_or_default();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                data.len()
            );
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.write_all(&data).await;
        }
        "HEAD" => {
            let data = objects.lock().expect("objects").get(&path).cloned();
            let response = match data {
                Some(data) => format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data.len()
                ),
                None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_string(),
            };
            let _ = socket.write_all(response.as_bytes()).await;
        }
        _ => {
            let _ = socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nETag: \"mock\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
        }
    }
}

async fn spawn_mock() -> (String, Objects, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("addr");
    let objects: Objects = Arc::new(Mutex::new(HashMap::new()));
    let store = objects.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                break;
            };
            let objects = store.clone();
            tokio::spawn(handler(socket, objects));
        }
    });
    (format!("http://{address}"), objects, task)
}

#[tokio::test]
async fn s3_mirror_uploads_and_downloads() {
    let (endpoint, objects, server) = spawn_mock().await;
    let root = tempfile::tempdir().expect("archive");
    tokio::fs::create_dir_all(root.path().join("mail/INBOX"))
        .await
        .expect("dirs");
    tokio::fs::write(root.path().join("mail/INBOX/1.eml"), b"hello")
        .await
        .expect("file");
    let config = S3Config {
        enabled: true,
        endpoint,
        region: "us-east-1".into(),
        bucket: "test".into(),
        prefix: "archive".into(),
        access_key: "access".into(),
        path_style: true,
    };
    let mirror = S3Mirror::from_config(&config, "secret")
        .expect("config")
        .expect("mirror");
    let (uploaded, bytes) = mirror.upload_archive(root.path()).await.expect("upload");
    assert_eq!(uploaded, 1);
    assert_eq!(bytes, 5);
    assert!(objects
        .lock()
        .expect("objects")
        .contains_key("test/archive/mail/INBOX/1.eml"));

    tokio::fs::remove_file(root.path().join("mail/INBOX/1.eml"))
        .await
        .expect("remove");
    assert!(mirror
        .ensure_local(root.path(), "mail/INBOX/1.eml")
        .await
        .expect("download"));
    assert_eq!(
        tokio::fs::read(root.path().join("mail/INBOX/1.eml"))
            .await
            .expect("read"),
        b"hello"
    );
    server.abort();
}
