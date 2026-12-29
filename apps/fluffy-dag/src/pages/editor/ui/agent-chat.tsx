import { AtSign, X } from "lucide-react";
import { Suspense, lazy } from "react";
import type { Agent, Mention } from "@yoophi/workbench-agent-chat";
import { AgentChat as Chat, useMentions, type MentionProps } from "@yoophi/workbench-agent-chat/ui";
import { sessionNotePattern } from "../../../features/agent-chat";

const AgentMarkdown = lazy(() => import("./agent-markdown"));

/** The package's chip cannot show the node id the agent is given, so an attachment keeps its own. */
function NodeMention({ mention, remove }: MentionProps) {
  if (!remove) return <span className="agent-mention"><AtSign size={12} aria-hidden="true" />{mention.title}</span>;
  return (
    <span className="agent-mention" title={`@node#${mention.id}`}>
      <AtSign size={12} aria-hidden="true" /><span>{mention.title || mention.id}</span>
      <button type="button" aria-label={`${mention.title || mention.id} 첨부 빼기`} onClick={remove}><X size={12} /></button>
    </span>
  );
}

/**
 * Floating over the canvas: a message box, with the conversation above it once it has started.
 * `selected` are the nodes selected on the canvas; they are attached to the next message.
 */
export function AgentChat({ agent, selected }: { agent: Agent; selected: Mention[] }) {
  return <Chat agent={agent} {...useMentions(selected)} Mention={NodeMention} intro={sessionNotePattern}
    toolsUnavailable="이 에이전트는 DAG를 고칠 수 없습니다." placeholder="이 계획에 대해 무엇이든 물어보세요"
    answer={text => <Suspense fallback={<p className="agent-message-agent">{text}</p>}><AgentMarkdown text={text} /></Suspense>} />;
}
