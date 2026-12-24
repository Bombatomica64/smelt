import type { int32 } from "bun";
class Hub { spoke: Spoke; name: string; constructor(name: string) { this.name = name; this.spoke = new Spoke(this); } }
class Spoke { early: string; constructor(public hub: Hub) { this.early = String(hub.spoke === undefined) + typeof hub.spoke; } }
const hub = new Hub("h");
console.log(hub);
console.log(hub.spoke, hub.spoke.hub === hub, hub.spoke.hub.spoke === hub.spoke);
class Ring { next: Ring; at: int32; constructor(at: int32) { this.at = at; this.next = this; } }
const ring = new Ring(3);
console.log(ring);
const second = new Ring(4); second.next = ring; ring.next = second;
console.log(ring, ring.next.next === ring, ring.next.next.at / 2);
class Late { peer!: Late; n: int32 = 1; }
const late = new Late();
console.log(late.peer === undefined, String(late.peer), late.n);
late.peer = late;
console.log(late, late.peer.peer.n);
console.log([hub, ring].length, new Set([ring, second, ring.next]).size);
interface Loop { self: Loop; n: number }
class Knot { owner: Knot; constructor(public n: number) { this.owner = this; } get self(): Loop { return this; } }
const knot = new Knot(7);
console.log(knot, knot.self === knot, knot.self.self === knot.owner);
const held: unknown = knot;
console.log(held, held === (knot.self as unknown));
interface Spot { row: int32; tag: string; }
class Grid {
  spots: Spot[] = []; owner: Grid;
  constructor() { this.owner = this; }
  add(s: Spot): this { this.spots.push(s); return this; }
}
const grid = new Grid().add({ row: 1, tag: "a" }).add({ row: 2, tag: "b" });
for (let i = 0; i < grid.spots.length; i++) grid.spots[i] = { row: ((i * 5) % 4) | 0, tag: `t${i}` };
console.log(grid, JSON.stringify(grid.spots), grid.spots[grid.spots.length >> 1]);
function spot(text: string): string { try { const s = JSON.parse(text) as Spot; return s.tag + s.row / 2; } catch (e) { return String(e instanceof TypeError); } }
console.log(spot('{"row":5,"tag":"x"}'), spot('{"tag":"x","row":-3}'));
