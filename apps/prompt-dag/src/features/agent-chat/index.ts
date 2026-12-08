import { invoke, isTauri } from "@tauri-apps/api/core";
import { homeDir } from "@tauri-apps/api/path";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { useAgent, type AgentOptions } from "@yoophi/workbench-agent-chat";
import type { ConnectionInfo } from "@yoophi/workbench-client";

// The MCP tools address a document by its ID; the window ID is there for a document open in two windows.
const sessionNote = (documentId: string, window: string) =>
  `[prompt-dag] 이 대화는 PromptDAG 창 "${window}"에 열린 문서(documentId: ${documentId})에 대한 것입니다. prompt-dag MCP 도구에는 이 documentId 를 쓰세요. `
  + `메시지가 @node#<id> "<제목>" 줄로 시작하면 사용자가 그 노드를 선택하고 한 말이며, <id>는 MCP 도구가 받는 노드 id 입니다.\n\n`;

/** Matches the note whatever window it named: a resumed conversation began in an earlier app run. */
export const sessionNotePattern = /^\[prompt-dag\][^\n]*\n\n/;

const wiring: Omit<AgentOptions, "sessionKey" | "cwd" | "intro"> = {
  // The Agentic Workbench server runs the ACP agents; a plain browser has none.
  connection: isTauri() ? () => invoke<ConnectionInfo>("agent_connection") : null,
  mcp: { name: "prompt-dag", url: () => invoke<string>("mcp_url") },
  storagePrefix: "prompt-dag",
};

/**
 * One agent session for this window's document, kept under the document's ID so an unsaved document continues too.
 * The agent works in the document's folder, or home for an unsaved one.
 */
export const useDocumentAgent = (documentId: string, path: string | null) =>
  useAgent({
    ...wiring,
    sessionKey: documentId,
    cwd: () => path?.replace(/[/\\][^/\\]*$/, "") ?? homeDir(),
    intro: () => sessionNote(documentId, getCurrentWebviewWindow().label),
  // The session follows the document: opening another one in this window starts over.
  }, generationOf(documentId));

const generations = new Map<string, number>();
function generationOf(documentId: string) {
  if (!generations.has(documentId)) generations.set(documentId, generations.size);
  return generations.get(documentId)!;
}
