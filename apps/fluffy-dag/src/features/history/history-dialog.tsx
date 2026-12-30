import { Button, IconButton } from "@yoophi/app-kit-react";
import { Bot, FileText, User, X } from "lucide-react";
import { useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import type { Author, Version } from "./api";
import type { History } from "./use-history";
import "./history.css";

const authors: Record<Author, [string, typeof Bot]> = { me: ["나", User], agent: ["에이전트 (MCP)", Bot], file: ["불러온 문서", FileText] };
const day = new Intl.DateTimeFormat("ko-KR", { dateStyle: "long" });
const time = new Intl.DateTimeFormat("ko-KR", { timeStyle: "medium" });

type Props<T> = {
  history: History<T>;
  /** Draws a version, read-only. */
  render: (document: T) => ReactNode;
  /** Puts a version back as the user's own change. */
  restore: (document: T) => void;
  /** Saves the document as it is now to another file, without its history. */
  saveShareCopy: () => void;
  locked?: boolean;
};

export function HistoryDialog<T>(props: Props<T>) {
  return props.history.versions ? createPortal(<Dialog {...props} versions={props.history.versions} />, document.body) : null;
}

function Dialog<T>({ history, render, restore, saveShareCopy, locked, versions }: Props<T> & { versions: Version[] }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  const { viewing } = history;
  const days = new Map<string, Version[]>();
  for (const version of versions) {
    const date = day.format(version.at);
    days.set(date, [...days.get(date) ?? [], version]);
  }
  return (
    <dialog ref={dialog} className="history-dialog" aria-labelledby="history-title"
      onKeyDown={(event) => event.stopPropagation()}
      onCancel={(event) => { event.preventDefault(); history.close(); }}>
      <header>
        <h2 id="history-title">편집 히스토리</h2>
        <IconButton type="button" aria-label="닫기" onClick={history.close}><X size={17} /></IconButton>
      </header>
      <section className="history-view" aria-label="선택한 시점의 문서">
        {viewing
          ? <div key={viewing.version.name} className="history-document">{render(viewing.document)}</div>
          : <p>{versions.length ? "불러오는 중…" : "아직 기록이 없습니다. 문서를 고치면 이곳에 시점별로 남습니다."}</p>}
      </section>
      <nav aria-label="편집 시점">
        {[...days].map(([date, list]) => (
          <section key={date}>
            <h3>{date}</h3>
            {list.map((version) => {
              const [label, Icon] = authors[version.by];
              return (
                <button key={version.name} type="button" data-by={version.by}
                  aria-current={viewing?.version.name === version.name || undefined} onClick={() => void history.view(version)}>
                  <strong>{time.format(version.at)}{version === versions[0] && " · 현재"}</strong>
                  <span><Icon size={13} aria-hidden="true" /> {label}</span>
                </button>
              );
            })}
          </section>
        ))}
      </nav>
      <footer>
        <span>문서 파일에는 지운 내용까지 담긴 이 히스토리가 함께 저장됩니다. 남에게 보낼 때는 공유용 사본을 쓰세요.</span>
        <Button type="button" variant="outline" disabled={locked} onClick={() => { history.close(); saveShareCopy(); }}>공유용 사본 저장…</Button>
        <Button type="button" variant="outline" onClick={history.close}>닫기</Button>
        <Button type="button" disabled={locked || !viewing || viewing.version === versions[0]}
          onClick={() => { history.split(); if (viewing) restore(viewing.document); history.close(); }}>이 버전으로 복원</Button>
      </footer>
    </dialog>
  );
}
