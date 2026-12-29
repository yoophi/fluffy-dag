import { X } from "lucide-react";
import { useEffect, useRef } from "react";
import type { Agent } from "@yoophi/workbench-agent-chat";
import { AgentModels } from "@yoophi/workbench-agent-chat/ui";

/** A native modal dialog: Esc closes it and focus stays inside. */
export function SettingsDialog({ open, close, agent }: { open: boolean; close: () => void; agent: Agent }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (open) dialog.current?.showModal();
    else dialog.current?.close();
  }, [open]);
  return (
    <dialog ref={dialog} className="settings-dialog" aria-labelledby="settings-title" onClose={close}
      onClick={event => { if (event.target === event.currentTarget) close(); }}>
      <header><h2 id="settings-title">설정</h2><button type="button" aria-label="닫기" onClick={close}><X size={17} /></button></header>
      <section aria-labelledby="settings-model">
        <h3 id="settings-model">모델</h3>
        <p>질문과 문서 맥락은 선택한 에이전트로 전송됩니다.</p>
        {open && <AgentModels agent={agent} name="settings-model" />}
      </section>
    </dialog>
  );
}
