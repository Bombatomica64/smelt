import * as ns from "./a.ts";
import * as inner from "./c.ts";
import Anon, { Alias, Box, Geo, first, head, rest, label } from "./a.ts";

export function tally(): string {
  ns.Counter.count = 20;
  const made = ns.Counter.make();
  ns.add(3);
  const before = ns.pick(1);
  ns.swap();
  return [
    ns.Counter.count,
    made.step,
    ns.Color.Blue,
    inner.nested.Counter.count,
    inner.nested.Color.Red,
    new Alias().step,
    Alias.count,
    Box.size,
    new ns.Box().width,
    Geo.area(2),
    ns.Geo.unit,
    new ns.Geo.Point().x,
    Geo.Point.origin,
    ns.scaled(2),
    first + ns.second,
    head,
    rest.length,
    ns.total,
    ns.pending,
    ns.holder.n,
    before,
    ns.pick(1),
    label,
    Anon.tag,
    new Anon().name,
  ].join(" ");
}
