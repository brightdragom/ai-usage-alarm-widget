import type { PhoneStatus, SentAlert } from "../usage/contract";
import { dateTimeText } from "../usage/format";
import { useLive } from "../usage/live";
import type { Source } from "../usage/source";

const PHONE_TEXT: Record<PhoneStatus, string> = {
  sending: "휴대폰으로 보내는 중",
  sent: "휴대폰으로도 보냄",
  failed: "휴대폰으로 보내지 못함",
  scheduled: "휴대폰에는 미리 예약함",
  too_old: "초기화된 지 한 시간이 넘어 휴대폰으로는 보내지 않음",
};

const load = (source: Source) => source.recentAlerts();

/** 알림이 언제 왜 왔는지 나중에 확인하는 곳. */
export function RecentAlerts() {
  const alerts = useLive(load);
  return (
    <details className="recent">
      <summary>최근 알림</summary>
      {alerts.kind === "failed" && <p role="alert">최근 알림을 불러오지 못했습니다. {alerts.message}</p>}
      {alerts.kind === "ready" && alerts.value.length === 0 && <p>아직 보낸 알림이 없습니다.</p>}
      {alerts.kind === "ready" && alerts.value.length > 0 && (
        <>
          <p>이 컴퓨터의 위젯이 보낸 알림을 20개까지 보여줍니다.</p>
          <ol>
            {alerts.value.map((alert, index) => (
              // oxlint-disable-next-line react/no-array-index-key -- 한꺼번에 보낸 알림은 시각이 같다
              <Item key={`${alert.at}-${index}`} alert={alert} />
            ))}
          </ol>
        </>
      )}
    </details>
  );
}

function Item({ alert: { at, title, body, resetAt, phone } }: { alert: SentAlert }) {
  const details = [
    body,
    resetAt === null ? null : `초기화 예정이던 시각: ${dateTimeText(resetAt)}`,
    phone === null ? null : PHONE_TEXT[phone],
  ].filter((text) => text !== null);
  return (
    <li>
      <span>{title}</span>
      <time dateTime={new Date(at * 1000).toISOString()}>{dateTimeText(at)}</time>
      {details.map((text) => (
        <span key={text} className="state">
          {text}
        </span>
      ))}
    </li>
  );
}
