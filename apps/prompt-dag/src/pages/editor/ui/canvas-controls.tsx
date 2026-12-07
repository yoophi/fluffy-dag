import { Panel, useStore, useStoreApi, useReactFlow, type XYPosition } from "@xyflow/react";
import { Focus, Lock, Maximize, Minus, Plus, ScanSearch, Unlock } from "lucide-react";
import { useEffect, useState, type PointerEvent } from "react";

import { Button } from "@yoophi/ui/components/button";

function localPoint(event: PointerEvent<HTMLDivElement>) {
  const box = event.currentTarget.getBoundingClientRect();
  return {
    x: Math.max(0, Math.min(box.width, event.clientX - box.left)),
    y: Math.max(0, Math.min(box.height, event.clientY - box.top)),
  };
}

export function CanvasControls({ locked, fitting, onManualZoom, onToggleFit }: {
  locked: boolean; fitting: boolean; onManualZoom: () => void; onToggleFit: () => void;
}) {
  const { fitBounds, fitView, screenToFlowPosition, zoomIn, zoomOut } = useReactFlow();
  const store = useStoreApi();
  const percent = useStore(state => Math.round(state.transform[2] * 100));
  const atMin = useStore(state => state.transform[2] <= state.minZoom);
  const atMax = useStore(state => state.transform[2] >= state.maxZoom);
  const interactive = useStore(state => state.nodesDraggable || state.nodesConnectable || state.elementsSelectable);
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
    <Panel position="bottom-right" className="editor-zoom" role="group" aria-label="캔버스 배율">
      <Button type="button" variant="ghost" size="icon" className="react-flow__controls-zoomout" aria-label="축소" title="축소 (-)"
        disabled={atMin} onClick={() => { onManualZoom(); void zoomOut(); }}><Minus size={16} /></Button>
      <output aria-label="현재 배율">{percent}%</output>
      <Button type="button" variant="ghost" size="icon" className="react-flow__controls-zoomin" aria-label="확대" title="확대 (+)"
        disabled={atMax} onClick={() => { onManualZoom(); void zoomIn(); }}><Plus size={16} /></Button>
      <Button type="button" variant="ghost" size="icon" className="react-flow__controls-fitview" aria-label="전체 맞춤" title="전체 맞춤 (F)"
        onClick={() => void fitView()}><Maximize size={16} /></Button>
      <Button type="button" variant="ghost" size="icon" aria-label="화면 맞춤 유지" title="화면 맞춤 유지" aria-pressed={fitting}
        onClick={onToggleFit}><Focus size={16} /></Button>
      <Button type="button" variant="ghost" size="icon" title="영역 확대 (Esc로 취소)" aria-label="영역 확대" aria-pressed={active}
        onClick={() => active ? cancel() : setActive(true)}><ScanSearch size={16} /></Button>
      {!locked && <Button type="button" variant="ghost" size="icon" className="react-flow__controls-interactive"
        aria-label="조작 잠금" title="조작 잠금·해제 (L)" aria-pressed={!interactive}
        onClick={() => store.setState({ nodesDraggable: !interactive, nodesConnectable: !interactive, elementsSelectable: !interactive })}>
        {interactive ? <Unlock size={16} /> : <Lock size={16} />}
      </Button>}
    </Panel>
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
