import { boxOf, type DagNode } from "../../../entities/dag";

export function groupBounds(nodes: DagNode[]) {
  const boxes = nodes.map(boxOf);
  const x = Math.min(...boxes.map(box => box.x)) - 24;
  const y = Math.min(...boxes.map(box => box.y)) - 44;
  return {
    x, y,
    width: Math.max(...boxes.map(box => box.x + box.width)) - x + 24,
    height: Math.max(...boxes.map(box => box.y + box.height)) - y + 24,
  };
}

/** Document coordinates are absolute. Moving a group applies the same delta to every member. */
export function moveGroupMembers(before: DagNode[], after: DagNode[]) {
  const previous = new Map(before.map(node => [node.id, node.position]));
  const deltas = new Map<string, { x: number; y: number }>();
  for (const group of after) {
    const from = previous.get(group.id);
    if (!group.data.members || !from || from === group.position) continue;
    const delta = { x: group.position.x - from.x, y: group.position.y - from.y };
    for (const id of group.data.members) deltas.set(id, delta);
  }
  if (!deltas.size) return after;
  return after.map(node => {
    const delta = deltas.get(node.id);
    return delta ? { ...node, position: { x: node.position.x + delta.x, y: node.position.y + delta.y } } : node;
  });
}
