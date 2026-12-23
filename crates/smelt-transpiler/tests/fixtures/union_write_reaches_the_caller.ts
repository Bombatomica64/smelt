interface AAssign { kind: "a"; size: number }
interface BAssign { kind: "b"; size: number }
type UAssign = AAssign | BAssign;
function writeAssign(s: UAssign): void { s.size = 9; }
interface APlus { kind: "a"; size: number }
interface BPlus { kind: "b"; size: number }
type UPlus = APlus | BPlus;
function writePlus(s: UPlus): void { s.size += 5; }
interface AInc { kind: "a"; size: number }
interface BInc { kind: "b"; size: number }
type UInc = AInc | BInc;
function writeInc(s: UInc): void { s.size++; }
interface ADestr { kind: "a"; size: number }
interface BDestr { kind: "b"; size: number }
type UDestr = ADestr | BDestr;
function writeDestr(s: UDestr): void { [s.size] = [40]; }
interface AMaybe { kind: "a"; size: number }
interface BMaybe { kind: "b"; size: number }
type UMaybe = AMaybe | BMaybe;
function writeMaybe(s: UMaybe | undefined): void { if (s) s.size = 12; }
interface AAlias { kind: "a"; size: number }
interface BAlias { kind: "b"; size: number }
type UAlias = AAlias | BAlias;
function writeAlias(s: UAlias): void { const t = s; t.size = 13; }
interface AField { kind: "a"; size: number }
interface BField { kind: "b"; size: number }
type UField = AField | BField;
interface Holder { shape: UField }
const writeField = (h: Holder): void => { h.shape.size = 14; };
interface AItem { kind: "a"; size: number }
interface BItem { kind: "b"; size: number }
type UItem = AItem | BItem;
const writeItem = (l: UItem[]): void => { l[0].size = 15; };
interface AEach { kind: "a"; size: number }
interface BEach { kind: "b"; size: number }
type UEach = AEach | BEach;
const writeEach = (l: UEach[]): void => { for (const s of l) s.size += 1; };
interface AValue { kind: "a"; size: number }
interface BValue { kind: "b"; size: number }
type UValue = AValue | BValue;
const writeValue = (m: Map<string, UValue>): void => { const s = m.get("a"); if (s) s.size = 16; };
interface AClosure { kind: "a"; size: number }
interface BClosure { kind: "b"; size: number }
type UClosure = AClosure | BClosure;
function writeClosure(s: UClosure): () => void { return () => { s.size = 17; }; }
interface ARuled { kind: "a"; size: number }
interface BRuled { kind: "b"; size: number }
type URuled = ARuled | BRuled;
function writeRuled(s: URuled): void { if (s.kind === "b") s.size = 10; }
interface ALeft { kind: "a"; size: number }
interface BLeft { kind: "b"; size: number }
type ULeft = ALeft | BLeft;
function writeLeft(s: ULeft): void { if (s.kind === "b") return; s.size = 11; }
interface AKey { kind: "a"; size: number }
interface BKey { kind: "b"; size: number }
type UKey = AKey | BKey;
function writeKey(s: UKey): void { s["size"] = 18; }
function main(): void {
  const assignA: AAssign = { kind: "a", size: 1 };
  const assignB: BAssign = { kind: "b", size: 2 };
  writeAssign(assignA);
  writeAssign(assignB);
  console.log("assign", assignA.size, assignB.size);
  const plusA: APlus = { kind: "a", size: 1 };
  const plusB: BPlus = { kind: "b", size: 2 };
  writePlus(plusA);
  writePlus(plusB);
  console.log("plus", plusA.size, plusB.size);
  const incA: AInc = { kind: "a", size: 1 };
  const incB: BInc = { kind: "b", size: 2 };
  writeInc(incA);
  writeInc(incB);
  console.log("inc", incA.size, incB.size);
  const destrA: ADestr = { kind: "a", size: 1 };
  const destrB: BDestr = { kind: "b", size: 2 };
  writeDestr(destrA);
  writeDestr(destrB);
  console.log("destr", destrA.size, destrB.size);
  const maybeA: AMaybe = { kind: "a", size: 1 };
  const maybeB: BMaybe = { kind: "b", size: 2 };
  writeMaybe(maybeA);
  writeMaybe(maybeB);
  console.log("maybe", maybeA.size, maybeB.size);
  const aliasA: AAlias = { kind: "a", size: 1 };
  const aliasB: BAlias = { kind: "b", size: 2 };
  writeAlias(aliasA);
  writeAlias(aliasB);
  console.log("alias", aliasA.size, aliasB.size);
  const fieldA: AField = { kind: "a", size: 1 };
  const fieldB: BField = { kind: "b", size: 2 };
  writeField({ shape: fieldA });
  writeField({ shape: fieldB });
  console.log("field", fieldA.size, fieldB.size);
  const itemA: AItem = { kind: "a", size: 1 };
  const itemB: BItem = { kind: "b", size: 2 };
  writeItem([itemA]);
  writeItem([itemB]);
  console.log("item", itemA.size, itemB.size);
  const eachA: AEach = { kind: "a", size: 1 };
  const eachB: BEach = { kind: "b", size: 2 };
  writeEach([eachA]);
  writeEach([eachB]);
  console.log("each", eachA.size, eachB.size);
  const valueA: AValue = { kind: "a", size: 1 };
  const valueB: BValue = { kind: "b", size: 2 };
  writeValue(new Map<string, UValue>([["a", valueA]]));
  writeValue(new Map<string, UValue>([["a", valueB]]));
  console.log("value", valueA.size, valueB.size);
  const closureA: AClosure = { kind: "a", size: 1 };
  const closureB: BClosure = { kind: "b", size: 2 };
  writeClosure(closureA)();
  writeClosure(closureB)();
  console.log("closure", closureA.size, closureB.size);
  const ruledA: ARuled = { kind: "a", size: 1 };
  const ruledB: BRuled = { kind: "b", size: 2 };
  writeRuled(ruledA);
  writeRuled(ruledB);
  console.log("ruled", ruledA.size, ruledB.size);
  const leftA: ALeft = { kind: "a", size: 1 };
  const leftB: BLeft = { kind: "b", size: 2 };
  writeLeft(leftA);
  writeLeft(leftB);
  console.log("left", leftA.size, leftB.size);
  const keyA: AKey = { kind: "a", size: 1 };
  const keyB: BKey = { kind: "b", size: 2 };
  writeKey(keyA);
  writeKey(keyB);
  console.log("key", keyA.size, keyB.size);
}
main();
