import { Handle, Position } from "@xyflow/react";
import { portPoint, sides, slots } from "../model/edge-route";

const sideName = { top: "위", right: "오른쪽", bottom: "아래", left: "왼쪽" };

// In Loose mode each visible handle can be the start or the end of a connection.
export function SideHandles({ condition = false }: { condition?: boolean }) {
  return sides.flatMap(side => slots.map(slot => {
    const { x, y } = portPoint({ x: 0, y: 0, width: 100, height: 100 }, side, slot, condition);
    const label = `${sideName[side]} 연결점 ${slot + 2}`;
    return <Handle key={side + slot} type="source" id={`port:${side}:${slot}`}
      position={side as Position} className="side-port" title={label} aria-label={label}
      style={{ left: `${x}%`, top: `${y}%`, right: "auto", bottom: "auto", transform: "translate(-50%, -50%)" }} />;
  }));
}
