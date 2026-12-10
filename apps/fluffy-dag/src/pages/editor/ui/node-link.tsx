import { invoke, isTauri } from "@tauri-apps/api/core";
import { Input } from "@yoophi/ui/components/input";
import { ExternalLink } from "lucide-react";
import { useState } from "react";

function validLink(value: string) {
  return /^https?:\/\/[^/]/i.test(value) && !/[\s\\\p{Cc}]/u.test(value) && URL.canParse(value);
}

export function NodeLinkButton({ link }: { link: string }) {
  async function open() {
    if (!validLink(link)) return;
    if (isTauri()) {
      try {
        await invoke("open_node_link", { link });
      } catch (error) {
        window.alert(`링크를 열 수 없습니다. ${error}`);
      }
    } else {
      window.open(link, "_blank", "noopener,noreferrer");
    }
  }

  return <button type="button" className="node-link-button nodrag nopan" title={link}
    aria-label={`브라우저에서 열기 · ${link}`}
    onDoubleClick={event => event.stopPropagation()}
    onClick={event => { event.stopPropagation(); void open(); }}>
    <ExternalLink size={13} />
  </button>;
}

export function NodeLinkField({ link, disabled, onCommit }: {
  link?: string;
  disabled: boolean;
  onCommit: (link?: string) => void;
}) {
  const [draft, setDraft] = useState(link ?? "");
  const value = draft.trim();
  const invalid = !!value && !validLink(value);

  return <label>
    링크
    <Input type="url" value={draft} disabled={disabled} placeholder="https://example.com"
      aria-invalid={invalid} aria-describedby={invalid ? "node-link-error" : undefined}
      onChange={event => setDraft(event.target.value)}
      onKeyDown={event => { if (event.key === "Enter") event.currentTarget.blur(); }}
      onBlur={() => { if (!invalid && (value || undefined) !== link) onCommit(value || undefined); }} />
    {invalid && <small id="node-link-error">http:// 또는 https://로 시작하는 전체 주소를 입력하세요.</small>}
  </label>;
}
