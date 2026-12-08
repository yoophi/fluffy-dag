import { Check, ChevronUp, Settings } from "lucide-react";
import { useRef } from "react";
import type { Agent } from "./agent-models";

type Limit = Agent["limits"][number];

/** The plan window to summarize an agent by: the weekly one when the provider reports it. */
const mainWindow = (limit?: Limit) => limit?.windows?.find(item => item.label === "weekly") ?? limit?.windows?.[0];

function usageText(limit?: Limit) {
  return (limit?.windows ?? []).filter(item => item.usedPercent != null).map(item => {
    const used = Math.round(item.usedPercent!);
    const reset = item.resetsAt ? `, ${new Date(item.resetsAt).toLocaleString("ko-KR", { month: "numeric", day: "numeric", hour: "numeric", minute: "2-digit" })} 초기화` : "";
    return `${item.label}: ${used}% 사용, ${100 - used}% 남음${reset}`;
  });
}

function Ring({ used, label }: { used: number; label: string }) {
  return (
    <svg width="18" height="18" viewBox="0 0 20 20" role="img" aria-label={label}>
      <circle cx="10" cy="10" r="7" fill="none" stroke="var(--border)" strokeWidth="3" />
      {used > 0 && <circle cx="10" cy="10" r="7" fill="none" stroke="var(--primary)" strokeWidth="3"
        pathLength="100" strokeDasharray={`${used} 100`} transform="rotate(-90 10 10)" />}
    </svg>
  );
}

function PlanUsage({ limit }: { limit?: Limit }) {
  const main = mainWindow(limit);
  if (main?.usedPercent == null) return null;
  const used = Math.round(main.usedPercent);
  return <span className="agent-bar-usage" title={usageText(limit).join("\n")}>
    <Ring used={used} label={`${main.label} 사용량 ${used}%, ${100 - used}% 남음`} />{used}%
  </span>;
}

const sessionLabel = {
  creating: "세션 여는 중", ready: "입력 대기", busy: "응답 중", closing: "세션 닫는 중",
  uncertain: "연결 확인 필요", failed: "세션 오류", closed: "종료됨", lost: "연결 끊김",
};

/** Sidebar footer: the agent connection state and the model picker. */
export function AgentBar({ agent, openSettings }: { agent: Agent; openSettings: () => void }) {
  const menu = useRef<HTMLDivElement>(null);
  const state = agent.connection === "reconnecting" ? "서버 재연결 중"
    : agent.connection === "disconnected" ? "서버 연결 끊김"
    : agent.loading ? "연결 중"
    : agent.session ? sessionLabel[agent.session.status]
    : agent.agent ? "대화 준비" : "에이전트 없음";
  const tone = agent.connection === "disconnected" || !agent.agent && !agent.loading ? "off" : agent.session?.status === "busy" ? "busy" : "on";
  const model = agent.agent?.models?.find(item => item.id === agent.model)?.label;
  const limit = agent.limits.find(item => item.agentId === agent.agent?.id);
  const account = limit?.account;
  const identity = [account?.email, account?.plan, account?.organization].filter(Boolean).join(" · ");
  const percent = agent.usage?.size ? Math.round(100 * agent.usage.used / agent.usage.size) : null;
  return (
    <footer className="agent-bar" aria-label="에이전트">
      <button type="button" className="agent-bar-model" popoverTarget="agent-menu" disabled={!agent.agent} aria-label="모델 선택">
        <span className="agent-dot" data-tone={tone} aria-hidden="true" />
        <span className="agent-bar-name">{model ?? agent.agent?.label ?? "에이전트"}</span>
        <ChevronUp size={14} aria-hidden="true" />
      </button>
      <span className="agent-bar-state" role="status" title={agent.error || undefined}>{agent.error ? "오류" : state}</span>
      {agent.usage && percent !== null && <span className="agent-bar-context" title={`이 대화의 컨텍스트 사용량 ${percent}%`}>ctx {percent}%</span>}
      <PlanUsage limit={limit} />
      {identity && <span className="agent-bar-account" role="img" aria-label={`계정 ${identity}`} title={identity}>{(account?.email ?? identity)[0].toUpperCase()}</span>}
      <div id="agent-menu" ref={menu} popover="auto" className="agent-menu"
        onToggle={event => { if (event.newState === "open") void agent.refreshLimits(); }}>
        {identity && <p className="agent-menu-account">{identity}</p>}
        {agent.agents.map(item => (
          <div key={item.id} role="group" aria-label={item.label}>
            <h3>{item.label}<PlanUsage limit={agent.limits.find(found => found.agentId === item.id)} /></h3>
            {usageText(agent.limits.find(found => found.agentId === item.id)).map(line => <p key={line} className="agent-menu-usage">{line}</p>)}
            {[{ id: "", label: "기본 모델" }, ...(item.models ?? [])].map(option => {
              const checked = agent.agent?.id === item.id && agent.model === option.id;
              return (
                <button type="button" role="menuitemradio" aria-checked={checked} key={option.id}
                  onClick={() => { agent.select({ agent: item.id, model: option.id }); menu.current?.hidePopover(); }}>
                  <span>{option.label}</span>{checked && <Check size={15} aria-hidden="true" />}
                </button>
              );
            })}
          </div>
        ))}
        <button type="button" className="agent-menu-settings" onClick={() => { menu.current?.hidePopover(); openSettings(); }}>
          <Settings size={15} aria-hidden="true" /><span>설정…</span><kbd>⌘,</kbd>
        </button>
      </div>
    </footer>
  );
}
