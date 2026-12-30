//! 사용자가 발급한 Admin 키로 공식 비용 API를 조회한다.

use std::time::Duration;

use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::provider::{Provider, spend};
use crate::secret::ApiKey;
use crate::snapshot::{Reason, Source, UsageSnapshot};

/// 한 달은 최대 31일이라 한 쪽이면 충분하다. 응답이 이상해도 끝없이 요청하지 않게 막는다.
const MAX_PAGES: usize = 5;
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
const ANTHROPIC_VERSION: &str = "2026-10-21";
const ANTHROPIC_BETA: &str = "analytics-usage-cost-2026-08-24";

pub(crate) fn default_base(provider: Provider) -> &'static str {
    match provider {
        Provider::ClaudeApi => "https://api.anthropic.com",
        _ => "https://api.openai.com",
    }
}

/// 응답 코드는 부른 쪽이 직접 확인한다.
pub(crate) fn agent(timeout: Duration) -> Agent {
    Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        // 다른 주소로 넘기는 응답을 따라가면 키가 그쪽으로 전달될 수 있다.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .user_agent(concat!("ai-usage-widget/", env!("CARGO_PKG_VERSION")))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

pub(crate) fn poll(
    provider: Provider,
    base: &str,
    key: &ApiKey,
    budget: Option<f64>,
    now: i64,
    timeout: Duration,
) -> UsageSnapshot {
    let failed = |reason| UsageSnapshot::failed(provider, Source::AdminApi, reason);
    let Some((month_start, _)) = spend::month(now) else {
        return failed(Reason::PollFailed);
    };
    let agent = agent(timeout);
    let mut responses: Vec<spend::Response> = Vec::new();
    let mut page = None;
    while responses.len() < MAX_PAGES {
        let mut request = match provider {
            Provider::ClaudeApi => {
                let Ok(start) = jiff::Timestamp::from_second(month_start) else {
                    return failed(Reason::PollFailed);
                };
                agent
                    .get(format!("{base}/v1/organizations/analytics/cost"))
                    .query("starting_at", start.to_string())
                    .header("anthropic-version", ANTHROPIC_VERSION)
                    .header("anthropic-beta", ANTHROPIC_BETA)
                    .header("x-api-key", key.expose())
            }
            _ => agent
                .get(format!("{base}/v1/organization/costs"))
                .query("start_time", month_start.to_string())
                .query("limit", "31")
                .header("authorization", format!("Bearer {}", key.expose())),
        };
        if let Some(page) = &page {
            request = request.query("page", page);
        }
        let Ok(mut response) = request.call() else {
            return failed(Reason::PollFailed);
        };
        let status = response.status().as_u16();
        let body = response.body_mut().with_config().limit(MAX_BODY_BYTES);
        let Ok(body) = body.read_to_string() else {
            return failed(Reason::PollFailed);
        };
        responses.push((status, body));
        page = responses
            .last()
            .and_then(|last| spend::next_page(provider, last));
        if page.is_none() {
            return spend::parse(provider, &responses, budget, now);
        }
    }
    // 일부만 더한 금액은 실제보다 적다.
    failed(Reason::ParseFailed)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::snapshot::Status;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{self, Receiver};
    use std::thread;

    const NOW: i64 = 1_738_420_000;

    /// 정해진 응답을 차례로 돌려주고 받은 요청의 머리글과 본문을 모은다.
    /// 요청을 받은 차례대로 답하고, 받은 요청을 돌려준다.
    pub(crate) fn server(responses: Vec<(&'static str, String)>) -> (String, Receiver<String>) {
        let mut responses = responses.into_iter();
        let (sender, requests) = mpsc::channel();
        let base = serve(move |request| {
            let response = responses.next()?;
            let _ = sender.send(request);
            Some(response)
        });
        (base, requests)
    }

    /// `respond`가 `None`을 돌려줄 때까지 요청마다 부른다.
    pub(crate) fn serve(
        mut respond: impl FnMut(String) -> Option<(&'static str, String)> + Send + 'static,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            loop {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let head: Vec<String> = (&mut reader)
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|line| !line.is_empty())
                    .collect();
                let length = head.iter().find_map(|line| {
                    line.to_lowercase()
                        .strip_prefix("content-length: ")?
                        .parse()
                        .ok()
                });
                let mut sent = String::new();
                reader
                    .take(length.unwrap_or(0))
                    .read_to_string(&mut sent)
                    .unwrap();
                let request = format!("{}\n\n{sent}", head.join("\n"));
                let Some((status, body)) = respond(request) else {
                    return;
                };
                let length = body.len();
                write!(stream, "HTTP/1.1 {status}\r\nconnection: close\r\ncontent-length: {length}\r\n\r\n{body}").unwrap();
            }
        });
        base
    }

    fn run(provider: Provider, base: &str) -> UsageSnapshot {
        let key = ApiKey::parse("test-key").unwrap();
        poll(
            provider,
            base,
            &key,
            Some(100.0),
            NOW,
            Duration::from_secs(5),
        )
    }

    pub(crate) fn openai_page(value: f64, next: &str) -> String {
        format!(
            r#"{{"data":[{{"results":[{{"amount":{{"value":{value},"currency":"usd"}}}}]}}],"next_page":{next}}}"#
        )
    }

    #[test]
    fn openai_pages_are_followed_and_summed() {
        let (base, requests) = server(vec![
            ("200 OK", openai_page(30.5, "\"abc\"")),
            ("200 OK", openai_page(11.5, "null")),
        ]);
        let snapshot = run(Provider::OpenAiApi, &base);
        assert_eq!(snapshot.windows[0].used_percent, Some(42.0));
        let first = requests.recv().unwrap().to_lowercase();
        assert!(
            first.starts_with("get /v1/organization/costs?start_time=1738368000&limit=31 "),
            "{first}"
        );
        assert!(first.contains("authorization: bearer test-key"));
        assert!(requests.recv().unwrap().contains("page=abc"));
        assert!(
            !serde_json::to_string(&snapshot)
                .unwrap()
                .contains("test-key")
        );
    }

    #[test]
    fn claude_request_matches_the_documented_shape() {
        let body = r#"{"data":[{"cost":{"amount":"1250.000000","currency":"USD"}}],"next_page":null,"data_refreshed_at":"2025-02-01T12:00:00Z"}"#;
        let (base, requests) = server(vec![("200 OK", body.to_owned())]);
        let snapshot = run(Provider::ClaudeApi, &base);
        assert_eq!(snapshot.credits.unwrap().used.as_deref(), Some("12.5"));
        let head = requests.recv().unwrap().to_lowercase();
        assert!(
            head.starts_with("get /v1/organizations/analytics/cost?starting_at=2025-02-01t00"),
            "{head}"
        );
        for header in [
            "x-api-key: test-key",
            "anthropic-version: 2026-10-21",
            "anthropic-beta: analytics-usage-cost-2026-08-24",
        ] {
            assert!(head.contains(header), "{header}");
        }
    }

    #[test]
    fn redirects_are_not_followed() {
        let (target, leaked) = server(vec![("200 OK", openai_page(1.0, "null"))]);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            write!(stream, "HTTP/1.1 302 Found\r\nlocation: {target}/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").unwrap();
        });
        assert_eq!(
            run(Provider::OpenAiApi, &base).reason,
            Some(Reason::PollFailed)
        );
        assert!(leaked.try_recv().is_err());
    }

    #[test]
    fn endless_paging_and_unreachable_servers_fail() {
        let page = || ("200 OK", openai_page(1.0, "\"again\""));
        let (base, _requests) = server((0..MAX_PAGES).map(|_| page()).collect());
        assert_eq!(
            run(Provider::OpenAiApi, &base).reason,
            Some(Reason::ParseFailed)
        );
        assert_eq!(
            run(Provider::OpenAiApi, "http://127.0.0.1:1").status,
            Status::Error
        );
    }

    /// 실제 서버에 가짜 키를 보내 주소와 TLS를 확인한다. `cargo test -p usage-core -- --ignored`
    #[test]
    #[ignore = "네트워크가 필요하다"]
    fn real_servers_reject_a_fake_key() {
        for provider in [Provider::OpenAiApi, Provider::ClaudeApi] {
            let snapshot = run(provider, default_base(provider));
            assert_eq!(snapshot.reason, Some(Reason::NotSignedIn), "{provider:?}");
        }
    }
}
