// A class stored where an object type is expected is the class itself, in every
// kind of slot: writes through the slot are the class's, and later writes to
// the class are read through it.
class Config { static version = 3; static tag: string | undefined = "t"; }
interface V { version: number; tag?: string }
function bump(v: V): number { v.version += 1; v.tag = undefined; return v.version; }
const xs: V[] = [Config, { version: 1 }];
for (const x of xs) console.log(bump(x), x.tag);
console.log(Config.version, Config.tag);
const later = (): V => Config;
later().version = 40;
const maybe: V | null = Config;
console.log(Config.version, maybe?.version);

function pick(b: boolean): V { return b ? Config : { version: 0 }; }
interface Holder { v: V; w?: V }
const h: Holder = { v: Config, w: Config };
const base: V[] = [{ version: 7 }];
const spread: V[] = [...base, Config];
const nested: V[][] = [[Config]];
const pair: [V, number] = [Config, 1];
const map = new Map<string, V>([["c", Config]]);
let slot: V | undefined; slot = Config;
function dflt(v: V = Config): number { return v.version; }
Config.version = 9;
console.log(pick(true).version, h.v.version, h.w?.version, spread[1].version, nested[0][0].version, pair[0].version);
console.log(map.get("c")?.version, slot.version, dflt());
base.push(Config); Config.version = 10; console.log(base[1].version);
class Keep { v: V = Config; constructor(readonly p: V) {} }
const k = new Keep(Config); Config.version = 11; console.log(k.v.version, k.p.version);
function none(): V | null { return null; }
const or = none() ?? Config; Config.version = 12; console.log(or.version);
