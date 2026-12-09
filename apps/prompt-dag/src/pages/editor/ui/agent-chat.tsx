import { ArrowUp, AtSign, ChevronDown, ChevronUp, X } from "lucide-react";
import { Suspense, lazy, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { readMessage, threadRows, type Mention } from "@yoophi/workbench-agent-chat";
import { sessionNotePattern } from "../../../features/agent-chat";
import type { Agent } from "./agent-models";

const AgentMarkdown = lazy(() => import("./agent-markdown"));

function UserMessage({ sent, pending }: { sent: string; pending?: boolean }) {
  const { text, mentions } = readMessage(sent, sessionNotePattern);
  return (
    <p className="agent-message-user" data-pending={pending || undefined}>
      {mentions.map(mention => <span key={mention.id} className="agent-mention"><AtSign size={12} aria-hidden="true" />{mention.title}</span>)}
      {text}
    </p>
  );
}

/**
 * Floating over the canvas: a message box, with the conversation above it once it has started.
 * `selected` are the nodes selected on the canvas; they are attached to the next message.
 */
export function AgentChat({ agent, selected }: { agent: Agent; selected: Mention[] }) {
  const [draft, setDraft] = useState("");
  const [open, setOpen] = useState(true);
  // Removing an attachment lasts until the selection changes.
  const selection = selected.map(item => item.id).join("\n");
  const [detached, setDetached] = useState<{ selection: string; ids: string[] }>({ selection: "", ids: [] });
  const mentions = selected.filter(item => detached.selection !== selection || !detached.ids.includes(item.id));
  const thread = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  // The webview has no `field-sizing: content`, so the box grows with its text here, up to the CSS max-height.
  useLayoutEffect(() => {
    const box = input.current;
    if (!box) return;
    box.style.height = "auto";
    box.style.height = `${box.scrollHeight}px`;
  }, [draft]);
  const { session } = agent;
  const rows = useMemo(() => threadRows(session?.events ?? []), [session?.events]);
  const shown = !!session && open;

  useEffect(() => {
    thread.current?.scrollTo({ top: thread.current.scrollHeight });
  }, [rows, agent.queue.length, agent.asking.length, shown]);

  async function send() {
    const text = draft.trim();
    if (!text) return;
    setDraft("");
    setOpen(true);
    if (!(await agent.submit(text, mentions))) setDraft(current => current || text);
  }

  return (
    <section className="agent-chat" aria-label="에이전트 대화">
      {shown && (
        <div className="agent-thread" ref={thread} role="log" aria-live="polite">
          {session.historyIncomplete && <p className="agent-thread-note">일부 대화 기록을 가져오지 못했습니다.</p>}
          {agent.mcpUnavailable && <p className="agent-thread-note">이 에이전트는 DAG를 고칠 수 없습니다.</p>}
          {agent.resumeFailure && <p className="agent-thread-note" title={agent.resumeFailure}>이전 대화를 이어가지 못해 새 대화로 시작했습니다.</p>}
          {rows.map(row => row.role === "user"
            ? <UserMessage key={row.key} sent={row.text} />
            : <Suspense key={row.key} fallback={<p className="agent-message-agent">{row.text}</p>}><AgentMarkdown text={row.text} /></Suspense>)}
          {agent.queue.map((sent, index) => <UserMessage key={index} sent={sent} pending />)}
          {agent.asking.map(permission => (
            <div key={permission.id} className="agent-permission" role="group" aria-label={permission.title}>
              <p>{permission.title}</p>
              <div>{permission.options.map(option => (
                <button type="button" key={option.optionId} disabled={permission.responding}
                  onClick={() => agent.respondPermission(permission.id, option.optionId)}>{option.name}</button>
              ))}</div>
            </div>
          ))}
          {session.status === "busy" && !agent.asking.length && <p className="agent-thread-note">응답 중…</p>}
        </div>
      )}
      {agent.error && <p className="agent-chat-error" role="alert">{agent.error}</p>}
      <form className="agent-input" onSubmit={event => { event.preventDefault(); void send(); }}>
        {session && (
          <button type="button" aria-label={open ? "대화 접기" : "대화 펼치기"} aria-expanded={open} onClick={() => setOpen(!open)}>
            {open ? <ChevronDown size={16} /> : <ChevronUp size={16} />}
          </button>
        )}
        <div className="agent-input-field">
          {mentions.length > 0 && (
            <div className="agent-mentions">
              {mentions.map(mention => (
                <span key={mention.id} className="agent-mention" title={`@node#${mention.id}`}>
                  <AtSign size={12} aria-hidden="true" /><span>{mention.title || mention.id}</span>
                  <button type="button" aria-label={`${mention.title || mention.id} 첨부 빼기`}
                    onClick={() => setDetached({ selection, ids: [...(detached.selection === selection ? detached.ids : []), mention.id] })}><X size={12} /></button>
                </span>
              ))}
            </div>
          )}
          <textarea ref={input} rows={1} value={draft} aria-label="에이전트에게 보낼 메시지" disabled={!agent.agent}
          placeholder={agent.agent ? "이 계획에 대해 무엇이든 물어보세요" : agent.loading ? "에이전트 연결 중…" : "에이전트를 쓸 수 없습니다"}
          onChange={event => setDraft(event.target.value)}
          onKeyDown={event => {
            // Enter also confirms a Korean IME composition; that Enter must not send.
            if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return;
            event.preventDefault();
            void send();
          }} />
        </div>
        <button type="submit" className="agent-send" aria-label="보내기" disabled={!agent.agent || !draft.trim()}><ArrowUp size={16} /></button>
      </form>
    </section>
  );
}
