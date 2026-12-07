import { ControlButton, Controls, useReactFlow, type XYPosition } from "@xyflow/react";
import { ScanSearch } from "lucide-react";
import { useEffect, useState, type PointerEvent } from "react";

function localPoint(event: PointerEvent<HTMLDivElement>) {
  const box = event.currentTarget.getBoundingClientRect();
  return {
    x: Math.max(0, Math.min(box.width, event.clientX - box.left)),
    y: Math.max(0, Math.min(box.height, event.clientY - box.top)),
  };
}

export function CanvasControls({ locked, onManualZoom }: { locked: boolean; onManualZoom: () => void }) {
  const { fitBounds, screenToFlowPosition } = useReactFlow();
  const [active, setActive] = useState(false);
  const [drag, setDrag] = useState<{ start: XYPosition; end: XYPosition } | null>(null);
  function cancel() {
    setDrag(null);
    setActive(false);
  }
  useEffect(() => {
    if (!active) return;
    function escape(event: KeyboardEvent) {
      if (event.key !== "Escape") return;
      event.stopImmediatePropagation();
      cancel();
    }
    window.addEventListener("keydown", escape, true);
    window.addEventListener("blur", cancel);
    return () => {
      window.removeEventListener("keydown", escape, true);
      window.removeEventListener("blur", cancel);
    };
  }, [active]);

  function finish(event: PointerEvent<HTMLDivElement>) {
    if (!event.currentTarget.hasPointerCapture(event.pointerId) || !drag) return;
    const end = localPoint(event);
    const box = event.currentTarget.getBoundingClientRect();
    const width = Math.abs(end.x - drag.start.x), height = Math.abs(end.y - drag.start.y);
    cancel();
    if (width < 4 || height < 4) return;
    const x = box.left + Math.min(end.x, drag.start.x), y = box.top + Math.min(end.y, drag.start.y);
    const start = screenToFlowPosition({ x, y });
    const stop = screenToFlowPosition({ x: x + width, y: y + height });
    onManualZoom();
    void fitBounds({ ...start, width: stop.x - start.x, height: stop.y - start.y }, { padding: 0 });
  }
  return <>
    <Controls onZoomIn={onManualZoom} onZoomOut={onManualZoom} showInteractive={!locked}>
      <ControlButton title="영역 확대 (드래그로 선택, Esc로 취소)" aria-label="영역 확대" aria-pressed={active}
        onClick={() => active ? cancel() : setActive(true)}><ScanSearch /></ControlButton>
    </Controls>
    {active && <div className="editor-region-zoom"
      onPointerDown={event => {
        if (event.button !== 0 || !event.isPrimary) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        const start = localPoint(event);
        setDrag({ start, end: start });
      }}
      onPointerMove={event => {
        if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
        const end = localPoint(event);
        setDrag(current => current && { ...current, end });
      }}
      onPointerUp={finish} onPointerCancel={cancel} onLostPointerCapture={cancel}>
      {drag && <div style={{
        left: Math.min(drag.start.x, drag.end.x), top: Math.min(drag.start.y, drag.end.y),
        width: Math.abs(drag.end.x - drag.start.x), height: Math.abs(drag.end.y - drag.start.y),
      }} />}
    </div>}
  </>;
}
