//! 텔레그램으로 물었을 때 답하는 글.

use jiff::tz::TimeZone;

use crate::snapshot::{Period, Reason, Source, Status, Unit, UsageSnapshot, UsageWindow};
use crate::words::{clock, full, label, local, percent, provider_name, what_to_do};

pub(crate) const HELP: &str = "/usage 지금 사용량 보기
/refresh 새로 조회해서 보기

컴퓨터와 위젯이 켜져 있어야 답합니다. 한도가 초기화되면 묻지 않아도 알려 드립니다.";

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// 위젯에 보이는 것과 같은 값. `exhausts_at`은 도구와 한도의 아이디를 받아 바닥날 것 같은 시각을 돌려준다.
pub(crate) fn usage(
    snapshots: &[UsageSnapshot],
    exhausts_at: impl Fn(&str, &str) -> Option<i64>,
    now: i64,
    zone: &TimeZone,
) -> String {
    if snapshots.is_empty() {
        return "도구를 조회하는 중입니다. 조금 뒤에 다시 물어보세요".to_owned();
    }
    let when = |at| when(at, now, zone).unwrap_or_default();
    let tools: Vec<_> = snapshots
        .iter()
        .filter(|snapshot| snapshot.reason != Some(Reason::NotInstalled))
        .map(|snapshot| {
            let name = provider_name(&snapshot.provider);
            let mut lines = vec![match snapshot.observed_at {
                Some(at) => format!("{name} · {}", age(now - at)),
                None => name.to_owned(),
            }];
            lines.extend(note(snapshot).map(str::to_owned));
            for window in snapshot.windows.iter().filter(|window| !window.disabled) {
                lines.push(limit(window, now, when));
                let at = exhausts_at(&snapshot.provider, &window.id);
                if let Some(at) = at.filter(|at| snapshot.status == Status::Ok && *at > now) {
                    lines.push(format!("  이 속도면 {}쯤 소진", when(at)));
                }
            }
            lines.extend(spending(snapshot));
            lines.join("\n")
        })
        .collect();
    if tools.is_empty() {
        return "연결한 도구가 없습니다. 컴퓨터의 위젯에서 연결해 주세요".to_owned();
    }
    tools.join("\n\n")
}

/// 값을 그대로 믿으면 안 되거나 값이 없는 까닭.
fn note(snapshot: &UsageSnapshot) -> Option<&'static str> {
    let reason = snapshot.reason?;
    Some(match (snapshot.status, reason) {
        (Status::Ok, _) => return None,
        (Status::Stale, Reason::WindowReset) => "초기화됨, 다음 측정 때 갱신",
        (Status::Stale, _) => "오래된 측정값입니다",
        (Status::Error, _) if snapshot.observed_at.is_some() => {
            "새로 조회하지 못해 이전에 읽은 값입니다"
        }
        (Status::Error, _) => "조회하지 못했습니다. 위젯이 다시 시도합니다",
        (Status::Unavailable, Reason::NoDataYet) => match snapshot.source {
            Source::AdminApi => "이번 달 비용이 아직 집계되지 않았습니다",
            _ => "도구를 한 번 사용하면 표시됩니다",
        },
        (Status::Unavailable, _) => what_to_do(&snapshot.provider, reason),
    })
}

fn limit(window: &UsageWindow, now: i64, when: impl Fn(i64) -> String) -> String {
    let used = match window.used_percent {
        Some(used) => format!("사용 {}", percent(used)),
        None => "—".to_owned(),
    };
    let reset = window.resets_at.map(|at| {
        let left = duration(at - now);
        format!(", {}에 초기화({left} 뒤)", when(at))
    });
    format!("- {}: {used}{}", label(window), reset.unwrap_or_default())
}

/// 위젯과 같은 표현을 쓴다(`src/usage/format.ts`의 `creditsText`).
fn spending(snapshot: &UsageSnapshot) -> Option<String> {
    let credits = snapshot.credits.as_ref()?;
    let amount = |value: &String| match credits.unit {
        Unit::Usd => format!("${value}"),
        Unit::Credit => value.clone(),
    };
    let mut parts = Vec::new();
    if let Some(used) = &credits.used {
        let period = match credits.period {
            Some(Period::Daily) => "오늘 ",
            Some(Period::Weekly) => "이번 주 ",
            Some(Period::Monthly) => "이번 달 ",
            None => "",
        };
        let kind = match snapshot.source {
            Source::AdminApi => "지출",
            _ => "추가 사용",
        };
        let limit = credits.limit.as_ref().map(amount);
        let limit = limit.map(|limit| format!(" / {limit}")).unwrap_or_default();
        parts.push(format!("{period}{kind} {}{limit}", amount(used)));
    }
    if credits.unlimited {
        parts.push("크레딧 무제한".to_owned());
    } else if let Some(balance) = &credits.balance {
        parts.push(format!("크레딧 잔액 {}", amount(balance)));
    }
    if parts.is_empty() {
        return None;
    }
    if credits.estimated {
        parts.push("추정치".to_owned());
    }
    Some(format!("- {}", parts.join(" · ")))
}

/// 오늘이면 시각만, 아니면 날짜까지.
fn when(at: i64, now: i64, zone: &TimeZone) -> Option<String> {
    let (at, now) = (local(at, zone.clone())?, local(now, zone.clone())?);
    Some(if at.date() == now.date() {
        clock(&at)
    } else {
        full(&at)
    })
}

fn age(secs: i64) -> String {
    match secs {
        ..MINUTE => "방금 측정".to_owned(),
        MINUTE..HOUR => format!("{}분 전 측정", secs / MINUTE),
        HOUR..DAY => format!("{}시간 전 측정", secs / HOUR),
        _ => format!("{}일 전 측정", secs / DAY),
    }
}

/// 올림해서 남은 시간이 0분으로 보이지 않게 한다.
fn duration(secs: i64) -> String {
    let minutes = (secs.max(0) + MINUTE - 1) / MINUTE;
    let (days, hours, minutes) = (minutes / (24 * 60), minutes / 60 % 24, minutes % 60);
    match (days, hours, minutes) {
        (0, 0, _) => format!("{minutes}분"),
        (0, _, 0) => format!("{hours}시간"),
        (0, _, _) => format!("{hours}시간 {minutes}분"),
        (_, 0, _) => format!("{days}일"),
        _ => format!("{days}일 {hours}시간"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 픽스처의 기대 결과를 입력으로 쓴다.
    fn expected(name: &str) -> UsageSnapshot {
        let path = format!("{}/../../fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(path).unwrap();
        let fixture: serde_json::Value = serde_json::from_str(&text).unwrap();
        serde_json::from_value(fixture["expected"].clone()).unwrap()
    }

    fn ask(snapshots: &[UsageSnapshot], now: i64) -> String {
        usage(snapshots, |_, _| None, now, &TimeZone::UTC)
    }

    #[test]
    fn shows_every_limit_with_when_it_resets_and_was_measured() {
        let mut claude = expected("claude-code/both-windows");
        // 2025-02-01 14:26:40 UTC
        let now = 1_738_420_000;
        claude.observed_at = Some(now - 200);
        claude.windows[0].resets_at = Some(now + 5580);
        claude.windows[1].resets_at = Some(now + 4 * DAY + 3 * HOUR);
        let codex = expected("codex/both-windows-with-credits");
        claude.windows[1].used_percent = Some(40.5);
        let text = usage(
            &[claude, codex],
            |provider, id| (provider == "claude-code" && id == "five_hour").then_some(now + 1800),
            now,
            &TimeZone::UTC,
        );
        let (first, second) = text.split_once("\n\n").unwrap();
        assert_eq!(
            first,
            "Claude Code · 3분 전 측정\n\
             - 5시간: 사용 24%, 오후 3시 59분에 초기화(1시간 33분 뒤)\n  \
             이 속도면 오후 2시 56분쯤 소진\n\
             - 7일: 사용 41%, 2월 5일 오후 5시 26분에 초기화(4일 3시간 뒤)"
        );
        assert!(second.starts_with("ChatGPT · Codex · "), "{second}");
        assert!(second.contains("크레딧 잔액 "), "{second}");
    }

    #[test]
    fn unknown_and_old_values_are_not_shown_as_current() {
        let old = expected("claude-code/source-idle");
        let now = old.observed_at.unwrap() + 2 * HOUR;
        let text = ask(std::slice::from_ref(&old), now);
        assert!(
            text.starts_with("Claude Code · 2시간 전 측정\n오래된 측정값입니다\n"),
            "{text}"
        );

        let mut reset = expected("claude-code/both-windows");
        let after = reset.windows[0].resets_at.unwrap() + 60;
        reset = reset.at(after, 300);
        let text = ask(&[reset], after);
        assert!(text.contains("초기화됨, 다음 측정 때 갱신"), "{text}");
        assert!(text.contains("- 5시간: —\n"), "{text}");
        assert!(!text.contains("0%"), "{text}");
    }

    #[test]
    fn says_what_to_do_when_there_is_no_value() {
        let text = ask(&[expected("codex/not-signed-in")], 0);
        assert_eq!(
            text,
            "ChatGPT · Codex\n로그인이 풀렸습니다. 위젯에서 '로그인'을 눌러 주세요"
        );
        assert!(ask(&[], 0).contains("조회하는 중"));
        let mut missing = expected("codex/not-signed-in");
        missing.reason = Some(Reason::NotInstalled);
        assert!(ask(&[missing], 0).contains("연결한 도구가 없습니다"));
    }

    #[test]
    fn spending_follows_the_widget() {
        let text = ask(&[expected("openai-api/over-budget")], 0);
        assert!(text.contains("- 월 예산: 사용 108%"), "{text}");
        assert!(text.contains("- 이번 달 지출 $"), "{text}");
    }

    #[test]
    fn durations_are_rounded_up() {
        for (secs, expected) in [
            (1, "1분"),
            (3600, "1시간"),
            (3601, "1시간 1분"),
            (DAY, "1일"),
            (DAY + HOUR, "1일 1시간"),
        ] {
            assert_eq!(duration(secs), expected);
        }
    }
}
