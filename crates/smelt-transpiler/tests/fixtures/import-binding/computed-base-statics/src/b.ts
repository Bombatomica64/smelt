import { Bush, Fern, Moss, Oak, Reed, Tree, Yew, written } from "./a.ts";

export function show(): string {
  const Held = Tree;
  const Made = written(8);
  return [
    Tree.size,
    Tree.grow(1),
    Tree.name,
    new Tree().height + new Tree().leaves,
    Held.size,
    Oak.size,
    Oak.grow(2),
    new Oak().acorns,
    Bush.size + new Bush().height + new Bush().twigs,
    Moss.size,
    Fern.size + new Fern().height,
    Reed.size,
    Yew.size + new Yew().height,
    Made.size + new Made().height,
  ].join(" ");
}
