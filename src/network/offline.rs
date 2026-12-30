//! Only synthetic responses on ephemeral loopback ports. No system browser or DNS.
use crate::app::collab::query::{http_base_from_ws, CollabQueryClient, HttpQueryClient};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::Duration;

fn listener() -> (TcpListener, String) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    (socket, origin)
}

// Wake the responder after the synchronous operation even when no request was made.
fn serve_once<T>(
    listener: TcpListener,
    response: String,
    operation: impl FnOnce() -> T,
) -> (T, Option<String>) {
    let address = listener.local_addr().unwrap();
    let worker = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(&stream);
        let mut request = String::new();
        if reader.read_line(&mut request).unwrap() == 0 {
            return None;
        }
        let mut line = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
        }
        stream.write_all(response.as_bytes()).unwrap();
        Some(request)
    });
    let result = operation();
    if !worker.is_finished() {
        drop(std::net::TcpStream::connect_timeout(
            &address,
            Duration::from_secs(1),
        ));
    }
    (result, worker.join().unwrap())
}

const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]";

#[test]
fn drawing_cannot_authorize_its_own_image_server() {
    let (socket, url) = listener();
    let (_, request) = serve_once(socket, OK.into(), || {
        crate::scene::model::image_model::resolve_image(&format!("{url}/drawing.png"))
    });
    assert_eq!(request, None);
}

#[test]
fn collaboration_requires_a_server_and_uses_the_selected_one() {
    assert!(http_base_from_ws("   ").is_err());
    let (socket, url) = listener();
    let server = http_base_from_ws(&format!("ws://{}/ws", &url[7..])).unwrap();
    let (result, request) = serve_once(socket, OK.into(), || {
        HttpQueryClient.fetch_pending_conflicts(&server, "demo A")
    });
    assert!(result.unwrap().is_empty());
    assert!(request
        .unwrap()
        .starts_with("GET /conflicts?drawing_id=demo%20A&"));
}

#[test]
fn collaboration_does_not_send_queries_to_another_origin() {
    let (first, server) = listener();
    let (other, destination) = listener();
    let redirect = format!(
        "HTTP/1.1 302 Found\r\nLocation: {destination}/other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let ((result, request), forwarded) = serve_once(other, OK.into(), || {
        serve_once(first, redirect, || {
            HttpQueryClient.fetch_pending_conflicts(&server, "demo")
        })
    });
    assert!(request.is_some());
    assert_eq!(forwarded, None);
    assert!(result.is_err());
}

#[test]
fn selected_folder_cannot_redirect_downloads() {
    let (first, server) = listener();
    let (other, destination) = listener();
    let redirect = format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: {destination}/other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let ((result, request), forwarded) = serve_once(other, OK.into(), || {
        serve_once(first, redirect, || {
            super::agent(Duration::from_secs(3))
                .get(format!("{server}/asset"))
                .call()
        })
    });
    assert!(request.is_some());
    assert_eq!(forwarded, None);
    assert!(result.is_err());
}

#[test]
fn image_permission_is_an_exact_origin() {
    let origin = Some("https://images.example:443/");
    assert_eq!(
        super::image_url("https://IMAGES.example/a?q=1#part", origin)
            .unwrap()
            .as_str(),
        "https://images.example/a?q=1"
    );
    for raw in [
        "http://images.example/a",
        "https://images.example:8443/a",
        "https://images.example.other/a",
        "https://user@images.example/a",
        "https://images.example@other.example/a",
        "https://images.example\\@other.example/a",
        "file:///image",
    ] {
        assert!(super::image_url(raw, origin).is_none());
    }
    for config in [
        None,
        Some(""),
        Some("*"),
        Some("https://images.example/sub"),
        Some("https://images.example/sub/.."),
        Some("https://images.example/?a"),
    ] {
        assert!(super::image_url("https://images.example/a", config).is_none());
    }
}

#[test]
fn configured_image_uses_its_origin_and_propagates_failure() {
    for (response, expected) in [
        (OK, Some(b"[]".to_vec())),
        (
            "HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            None,
        ),
    ] {
        let (socket, url) = listener();
        let (result, request) = serve_once(socket, response.into(), || {
            crate::scene::model::image_model::fetch_configured_image(
                &format!("{url}/demo.png"),
                Some(&url),
            )
        });
        assert_eq!(request.unwrap(), "GET /demo.png HTTP/1.1\r\n");
        assert_eq!(result, expected);
    }
}

#[test]
fn collaboration_keeps_service_errors_local() {
    let (socket, server) = listener();
    let (result, request) = serve_once(
        socket,
        "HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        || HttpQueryClient.fetch_pending_conflicts(&server, "demo"),
    );
    assert!(request.is_some());
    assert_eq!(result.unwrap_err().status, 503);
}

#[test]
fn offline_marketplace_stops_before_public_fallbacks() {
    use crate::plugin::marketplace;
    if super::public_enabled() {
        return;
    }
    assert_eq!(
        marketplace::fetch_registry().unwrap_err(),
        super::PUBLIC_DISABLED
    );
    assert_eq!(
        marketplace::fetch_releases("demo/repo").unwrap_err(),
        super::PUBLIC_DISABLED
    );
    assert_eq!(
        marketplace::fetch_readme("demo/repo").unwrap_err(),
        super::PUBLIC_DISABLED
    );
    assert!(!crate::io::update_check::enabled());
    assert_eq!(
        crate::discussions::fetch_discussions().err().as_deref(),
        Some(super::PUBLIC_DISABLED)
    );
    assert_eq!(
        crate::videos::fetch_playlist().err().as_deref(),
        Some(super::PUBLIC_DISABLED)
    );
    assert_eq!(
        crate::patreon::fetch_patrons().err().as_deref(),
        Some(super::PUBLIC_DISABLED)
    );
}

#[test]
fn web_boot_does_not_load_external_analytics_or_thumbnail_fallbacks() {
    let html = include_str!("../../web-app.html");
    assert!(!html.contains("src=\"https://"));
    assert!(!html.contains("src=\"http://"));
    let source = include_str!("../videos.rs");
    let (_, web) = source.split_once("async fn fetch_playlist_web").unwrap();
    assert!(!web.contains("https://i.ytimg.com"));
}

#[test]
fn download_guard_rejects_the_legacy_public_listing_before_transport() {
    if !super::public_enabled() {
        let uri = "https://API.GITHUB.COM./repos/sample";
        let parsed: ureq::http::Uri = uri.parse().unwrap();
        assert!(super::blocked_download(&parsed));
        assert!(!super::blocked_download(
            &"https://fonts.example/fonts/a".parse().unwrap()
        ));
    }
}
