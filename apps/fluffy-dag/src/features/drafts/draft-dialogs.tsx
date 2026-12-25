import { Button } from "@yoophi/app-kit-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import type { Drafts } from "./use-drafts";
import "./drafts.css";

/** Outside the app's root, which some apps make inert while a file operation waits. */
function Modal({ title, close, children }: { title: string; close: () => void; children: ReactNode }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
    // showModal focuses the first button, which discards work
    dialog.current?.querySelector<HTMLElement>("[data-safe]")?.focus();
  }, []);
  return createPortal(
    <dialog ref={dialog} className="draft-dialog" aria-labelledby="draft-dialog-title"
      onKeyDown={(event) => event.stopPropagation()}
      onCancel={(event) => { event.preventDefault(); close(); }}>
      <h2 id="draft-dialog-title">{title}</h2>
      {children}
    </dialog>,
    document.body,
  );
}

const time = new Intl.DateTimeFormat("ko-KR", { dateStyle: "medium", timeStyle: "short" });

export function DraftDialogs({ drafts }: { drafts: Drafts }) {
  const { asking, list } = drafts;
  const [discarding, setDiscarding] = useState<string | null>(null);
  if (asking) return (
    <Modal key="leave" title="저장하지 않은 변경이 있습니다" close={() => asking("cancel")}>
      <p>보관하면 다음에 앱을 켤 때 다시 열 수 있습니다. 파일 메뉴의 ‘보관된 임시본…’에도 남습니다.</p>
      <footer>
        <Button type="button" variant="outline" className="draft-discard" onClick={() => asking("discard")}>폐기</Button>
        <Button type="button" variant="outline" onClick={() => asking("cancel")}>취소</Button>
        <Button type="button" variant="outline" onClick={() => asking("keep")}>보관</Button>
        <Button type="button" data-safe onClick={() => asking("save")}>저장</Button>
      </footer>
    </Modal>
  );
  if (!list) return null;
  return (
    <Modal key="list" title="보관된 임시본" close={drafts.close}>
      <p>{list.length ? "저장하지 않은 작업입니다. 열거나 폐기하기 전까지 그대로 보관합니다." : "보관된 임시본이 없습니다."}</p>
      <ul>
        {list.map((draft) => (
          <li key={draft.id}>
            <div>
              <strong>{draft.title}</strong>
              <small title={draft.path ?? undefined}>{time.format(draft.keptAt)} · {draft.path?.split(/[\\/]/).pop() ?? "저장한 적 없음"}</small>
            </div>
            <Button type="button" variant="outline" className="draft-discard"
              onBlur={() => setDiscarding(null)}
              onClick={() => discarding === draft.id ? void drafts.discard(draft.id) : setDiscarding(draft.id)}>
              {discarding === draft.id ? "정말 폐기" : "폐기"}
            </Button>
            <Button type="button" onClick={() => void drafts.open(draft)}>열기</Button>
          </li>
        ))}
      </ul>
      <footer><Button type="button" variant="outline" data-safe onClick={drafts.close}>{list.length ? "나중에" : "닫기"}</Button></footer>
    </Modal>
  );
}
