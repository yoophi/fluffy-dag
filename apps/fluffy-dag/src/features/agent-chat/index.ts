import { invoke, isTauri } from "@tauri-apps/api/core";
import { homeDir } from "@tauri-apps/api/path";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { useAgent, type AgentOptions } from "@yoophi/workbench-agent-chat";
import type { ConnectionInfo } from "@yoophi/workbench-client";
import { useState } from "react";

// The MCP tools take a window ID that changes between app runs, so each session is told its window once.
const sessionNote = (window: string, documentId?: string) =>
  `[fluffy-dag] 이 대화는 fluffy-dag 창 "${window}"에 열린 문서${documentId ? `(documentId "${documentId}")` : ""}에 대한 것입니다. `
  + `fluffy-dag MCP 도구의 window 에는 "${window}"를 쓰세요. `
  + `메시지가 @node#<id> "<제목>" 줄로 시작하면 사용자가 그 노드를 선택하고 한 말이며, <id>는 MCP 도구가 쓰는 노드 id 입니다.\n\n`;

/** Matches the note whatever window it named: a resumed conversation began in an earlier app run. */
export const sessionNotePattern = /^\[(?:fluffy-dag|FluffyDAG|PromptDAG)\][^\n]*\n\n/;

/** Counts the documents this window has shown, so the agent starts over only when the document itself changes. */
export function useDocumentGeneration(documentId: string | null) {
  const [seen, setSeen] = useState({ documentId, generation: 0 });
  if (seen.documentId !== documentId) setSeen({ documentId, generation: seen.generation + 1 });
  return seen.documentId === documentId ? seen.generation : seen.generation + 1;
}

const wiring: Omit<AgentOptions, "sessionKey" | "cwd" | "intro"> = {
  // The Agentic Workbench server runs the ACP agents; a plain browser has none.
  connection: isTauri() ? () => invoke<ConnectionInfo>("agent_connection") : null,
  mcp: { name: "fluffy-dag", url: () => invoke<string | null>("mcp_url") },
  // Persisted session and preference keys are shared with earlier releases.
  storagePrefix: "prompt-dag",
};

/**
 * One agent session for this window's document, kept under its documentId.
 * The agent works in the document's workspace folder, else the file's folder, else home.
 */
export function useDocumentAgent(documentId: string | null, path: string | null, directory: string | undefined) {
  const generation = useDocumentGeneration(documentId);
  return useAgent({
    ...wiring,
    sessionKey: documentId,
    cwd: () => directory || path?.replace(/[/\\][^/\\]*$/, "") || homeDir(),
    intro: () => sessionNote(getCurrentWebviewWindow().label, documentId ?? undefined),
  }, generation);
}
