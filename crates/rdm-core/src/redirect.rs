tokio::task_local! {
    static REDIRECTED: std::cell::Cell<bool>;
}

pub(crate) async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response, (reqwest::Error, bool)> {
    REDIRECTED.scope(std::cell::Cell::new(false), async {
        request.send().await.map_err(|e| {
            let redirected = REDIRECTED.with(std::cell::Cell::get) && !e.is_redirect();
            (e, redirected)
        })
    }).await
}

pub(crate) fn reason((e, redirected): (reqwest::Error, bool)) -> String {
    let detail = crate::error::request_reason(&e);
    if redirected { format!("Setelah pengalihan: {detail}") } else { detail.into() }
}

fn http_loopback(url: &reqwest::Url) -> bool {
    url.scheme() == "http"
        && url.host_str().is_some_and(|host| {
            host == "localhost" || host == "[::1]"
                || host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
        })
}

fn allowed(previous: &reqwest::Url, next: &reqwest::Url) -> bool {
    !(previous.scheme() == "https" && next.scheme() != "https"
        || http_loopback(previous) && previous.origin() != next.origin())
}

pub(crate) fn policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().last().is_some_and(|previous| !allowed(previous, attempt.url())) {
            return attempt.error("Redirect sesi ditolak: downgrade HTTPS atau perpindahan origin HTTP loopback.");
        }
        let _ = REDIRECTED.try_with(|flag| flag.set(true));
        reqwest::redirect::Policy::default().redirect(attempt)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_redirects_stay_same_origin_and_https_never_downgrades() {
        for host in ["localhost", "127.0.0.1", "127.42.3.4", "[::1]"] {
            let source = reqwest::Url::parse(&format!("http://{host}:8002/file")).unwrap();
            assert!(allowed(&source, &source.join("/final").unwrap()));
            for target in ["http://example.test/file", "http://localhost:8003/file", "https://localhost:8002/file"] {
                assert!(!allowed(&source, &reqwest::Url::parse(target).unwrap()));
            }
        }
        assert!(!allowed(&reqwest::Url::parse("https://example.test:8002/file").unwrap(),
                         &reqwest::Url::parse("http://example.test:8002/file").unwrap()));
        assert!(allowed(&reqwest::Url::parse("https://example.test/file").unwrap(),
                        &reqwest::Url::parse("https://cdn.example.test/file").unwrap()));
    }

    #[tokio::test]
    async fn failed_redirect_keeps_stage_private_and_scoped() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/?token=PRIVATE", server.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut socket, _) = server.accept().unwrap();
            let _ = socket.read(&mut [0; 4096]).unwrap();
            drop(server);
            socket.write_all(b"HTTP/1.1 302 Found\r\nLocation: /end?token=PRIVATE\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        let client = reqwest::Client::builder().no_proxy().redirect(policy()).build().unwrap();
        let msg = reason(send(client.get(&url)).await.unwrap_err());
        thread.join().unwrap();
        assert!(msg.starts_with("Setelah pengalihan:") && !msg.contains("PRIVATE"));
        assert!(!send(client.get(&url)).await.unwrap_err().1);
    }

    #[tokio::test]
    async fn real_redirect_follows_local_path_but_never_contacts_other_port() {
        let source = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let target = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", source.server_addr());
        let target_url = format!("http://{}/sink", target.server_addr());
        let thread = std::thread::spawn(move || {
            for path in ["/start", "/final", "/escape"] {
                let request = source.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
                assert_eq!(request.url(), path);
                assert!(request.headers().iter().any(|h| h.field.equiv("Cookie") && h.value.as_str() == "session=fixture"));
                let response = if path == "/final" {
                    tiny_http::Response::from_string("payload")
                } else {
                    let location = if path == "/start" { "/final" } else { &target_url };
                    tiny_http::Response::from_string("").with_status_code(302)
                        .with_header(tiny_http::Header::from_bytes("Location", location).unwrap())
                };
                request.respond(response).unwrap();
            }
        });
        let client = reqwest::Client::builder().no_proxy().redirect(policy()).build().unwrap();
        let response = client.get(format!("{origin}/start")).header("Cookie", "session=fixture").send().await.unwrap();
        assert_eq!(response.text().await.unwrap(), "payload");
        assert!(client.get(format!("{origin}/escape")).header("Cookie", "session=fixture").send().await.unwrap_err().is_redirect());
        thread.join().unwrap();
        assert!(target.recv_timeout(std::time::Duration::from_millis(100)).unwrap().is_none());
    }
}
