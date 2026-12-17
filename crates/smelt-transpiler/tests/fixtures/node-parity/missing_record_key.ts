// Reads of a record by a key that may be missing, through every form a program
// writes them in. JavaScript gives `undefined`, which the checker's type leaves
// out. Each form runs twice: over a record that is typed in Rust (`typed..`,
// from `indexTyped`) and over one a library-shaped overload erases (`erased..`,
// from `indexBy`); and with the key present and missing.

interface Product { sku: string; name: string; price: number }
const products: Product[] = [{ sku: "a", name: "Apple", price: 3 }, { sku: "b", name: "Bun", price: 0 }];
type Bounded<T> = T extends Record<infer K, unknown> ? (string extends K ? T : Partial<T>) : never;
function dispatch(impl: (...args: any) => unknown, args: readonly unknown[]): unknown {
  return impl(...args);
}
function indexBy<T, K extends PropertyKey>(data: readonly T[], fn: (t: T) => K): Bounded<Record<K, T>>;
function indexBy(...args: readonly unknown[]): unknown {
  return dispatch(indexImpl, args);
}
function indexImpl<T, K extends PropertyKey>(data: readonly T[], fn: (t: T) => K): Bounded<Record<K, T>> {
  const out: Partial<Record<K, T>> = {};
  for (const item of data) out[fn(item)] = item;
  return out as Bounded<Record<K, T>>;
}
function indexTyped(items: readonly Product[]): Record<string, Product> {
  const out: Record<string, Product> = {};
  for (const item of items) out[item.sku] = item;
  return out;
}
function attempt(label: string, run: () => unknown): void {
  try { console.log(label, run()); } catch (e) { console.log(label, "threw", e instanceof TypeError); }
}

function nameOf(p: Product): string {
  return p === undefined ? "none" : p.name;
}

function typedConstGuard(k: string): number {
  const r = indexTyped(products);
  const p = r[k];
  if (p === undefined) return -1;
  return p.price;
}
function typedConstLoose(k: string): number {
  const r = indexTyped(products);
  const p = r[k];
  if (p == null) return -1;
  return p.price;
}
function typedPlain(k: string): string {
  const r = indexTyped(products);
  const p = r[k];
  return p.name;
}
function typedDirectField(k: string): string {
  const r = indexTyped(products);
  return r[k].name;
}
function typedDestr(k: string): number {
  const { [k]: p } = indexTyped(products);
  if (p === undefined) return -1;
  return p.price;
}
function typedDestrPlain(k: string): string {
  const { [k]: p } = indexTyped(products);
  return p.name;
}
function typedDestrDefault(k: string): string {
  const { [k]: p = products[1] } = indexTyped(products);
  return p.name;
}
function typedDestrNested(k: string): string {
  const { [k]: { name } } = indexTyped(products);
  return name;
}
function typedParam(k: string): number {
  const f = ({ a: p }: Record<string, Product>): number => p === undefined ? -1 : p.price;
  const g = ({ missing: p }: Record<string, Product>): number => p === undefined ? -1 : p.price;
  return k === "a" ? f(indexTyped(products)) : g(indexTyped(products));
}
function typedLet(k: string): number {
  const r = indexTyped(products);
  let p = r[k];
  if (p === undefined) p = products[1];
  return p.price;
}
function typedReassign(k: string): number {
  const r = indexTyped(products);
  let p = products[0];
  p = r[k];
  if (p === undefined) return -1;
  return p.price;
}
function typedReassignB(k: string): number {
  const r = indexTyped(products);
  let p = r["a"];
  p = r[k];
  return p === undefined ? -1 : p.price;
}
function typedDirectCmp(k: string): boolean {
  const r = indexTyped(products);
  return r[k] === undefined;
}
function typedDirectCmpNull(k: string): boolean {
  const r = indexTyped(products);
  return r[k] != null;
}
function typedStrictNull(k: string): boolean {
  const r = indexTyped(products);
  const p = r[k];
  return p === null;
}
function typedChain(k: string): number | undefined {
  const r = indexTyped(products);
  return r[k]?.price;
}
function typedChainBound(k: string): number | undefined {
  const r = indexTyped(products);
  const p = r[k];
  return p?.price;
}
function typedCoalesce(k: string): string {
  const r = indexTyped(products);
  return (r[k] ?? products[1]).name;
}
function typedCoalesceBound(k: string): string {
  const r = indexTyped(products);
  const p = r[k] ?? products[1];
  return p.name;
}
function typedTruthy(k: string): string {
  const r = indexTyped(products);
  const p = r[k];
  if (p) return p.name;
  return "none";
}
function typedNotTruthy(k: string): string {
  const r = indexTyped(products);
  const p = r[k];
  if (!p) return "none";
  return p.name;
}
function typedDirectTruthy(k: string): string {
  const r = indexTyped(products);
  if (r[k]) return "yes";
  return "none";
}
function typedBang(k: string): string {
  const r = indexTyped(products);
  const p = r[k]!;
  return p.name;
}
function typedBangGuard(k: string): string {
  const r = indexTyped(products);
  const p = r[k]!;
  return p === undefined ? "none" : p.name;
}
function typedIn(k: string): boolean {
  const r = indexTyped(products);
  return k in r;
}
function typedTypeof(k: string): string {
  const r = indexTyped(products);
  const p = r[k];
  return typeof p;
}
function typedRetOpt(k: string): Product | undefined {
  const r = indexTyped(products);
  return r[k];
}
function typedRetOptUse(k: string): string {
  const p = typedRetOpt(k);
  return p === undefined ? "none" : p.name;
}
function typedPass(k: string): string {
  const r = indexTyped(products);
  return nameOf(r[k]);
}
function typedPassBound(k: string): string {
  const r = indexTyped(products);
  const p = r[k];
  return nameOf(p);
}
function typedDotted(k: string): number {
  const r = indexTyped(products);
  const p = k === "a" ? r.a : r.missing;
  if (p === undefined) return -1;
  return p.price;
}
function typedDottedBound(k: string): number {
  const r = indexTyped(products);
  const p = r.missing;
  const q = r.a;
  return (p === undefined ? 100 : p.price) + (q === undefined ? 100 : q.price);
}
function typedClosure(k: string): number {
  const r = indexTyped(products);
  const p = r[k];
  const f = () => p === undefined ? -1 : p.price;
  return f();
}
function typedLog(k: string): string {
  const r = indexTyped(products);
  const p = r[k];
  return JSON.stringify([p]) + String(p === undefined);
}
function erasedConstGuard(k: string): number {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k];
  if (p === undefined) return -1;
  return p.price;
}
function erasedConstLoose(k: string): number {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k];
  if (p == null) return -1;
  return p.price;
}
function erasedPlain(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k];
  return p.name;
}
function erasedDirectField(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  return r[k].name;
}
function erasedDestr(k: string): number {
  const { [k]: p } = indexBy(products, (p) => p.sku);
  if (p === undefined) return -1;
  return p.price;
}
function erasedDestrPlain(k: string): string {
  const { [k]: p } = indexBy(products, (p) => p.sku);
  return p.name;
}
function erasedDestrDefault(k: string): string {
  const { [k]: p = products[1] } = indexBy(products, (p) => p.sku);
  return p.name;
}
function erasedDestrNested(k: string): string {
  const { [k]: { name } } = indexBy(products, (p) => p.sku);
  return name;
}
function erasedParam(k: string): number {
  const f = ({ a: p }: Record<string, Product>): number => p === undefined ? -1 : p.price;
  const g = ({ missing: p }: Record<string, Product>): number => p === undefined ? -1 : p.price;
  return k === "a" ? f(indexBy(products, (p) => p.sku)) : g(indexBy(products, (p) => p.sku));
}
function erasedLet(k: string): number {
  const r = indexBy(products, (p) => p.sku);
  let p = r[k];
  if (p === undefined) p = products[1];
  return p.price;
}
function erasedReassign(k: string): number {
  const r = indexBy(products, (p) => p.sku);
  let p = products[0];
  p = r[k];
  if (p === undefined) return -1;
  return p.price;
}
function erasedReassignB(k: string): number {
  const r = indexBy(products, (p) => p.sku);
  let p = r["a"];
  p = r[k];
  return p === undefined ? -1 : p.price;
}
function erasedDirectCmp(k: string): boolean {
  const r = indexBy(products, (p) => p.sku);
  return r[k] === undefined;
}
function erasedDirectCmpNull(k: string): boolean {
  const r = indexBy(products, (p) => p.sku);
  return r[k] != null;
}
function erasedStrictNull(k: string): boolean {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k];
  return p === null;
}
function erasedChain(k: string): number | undefined {
  const r = indexBy(products, (p) => p.sku);
  return r[k]?.price;
}
function erasedChainBound(k: string): number | undefined {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k];
  return p?.price;
}
function erasedCoalesce(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  return (r[k] ?? products[1]).name;
}
function erasedCoalesceBound(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k] ?? products[1];
  return p.name;
}
function erasedTruthy(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k];
  if (p) return p.name;
  return "none";
}
function erasedNotTruthy(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k];
  if (!p) return "none";
  return p.name;
}
function erasedDirectTruthy(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  if (r[k]) return "yes";
  return "none";
}
function erasedBang(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k]!;
  return p.name;
}
function erasedBangGuard(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k]!;
  return p === undefined ? "none" : p.name;
}
function erasedIn(k: string): boolean {
  const r = indexBy(products, (p) => p.sku);
  return k in r;
}
function erasedTypeof(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k];
  return typeof p;
}
function erasedRetOpt(k: string): Product | undefined {
  const r = indexBy(products, (p) => p.sku);
  return r[k];
}
function erasedRetOptUse(k: string): string {
  const p = erasedRetOpt(k);
  return p === undefined ? "none" : p.name;
}
function erasedPass(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  return nameOf(r[k]);
}
function erasedPassBound(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k];
  return nameOf(p);
}
function erasedDotted(k: string): number {
  const r = indexBy(products, (p) => p.sku);
  const p = k === "a" ? r.a : r.missing;
  if (p === undefined) return -1;
  return p.price;
}
function erasedDottedBound(k: string): number {
  const r = indexBy(products, (p) => p.sku);
  const p = r.missing;
  const q = r.a;
  return (p === undefined ? 100 : p.price) + (q === undefined ? 100 : q.price);
}
function erasedClosure(k: string): number {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k];
  const f = () => p === undefined ? -1 : p.price;
  return f();
}
function erasedLog(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  const p = r[k];
  return JSON.stringify([p]) + String(p === undefined);
}
attempt("typed constGuard a", () => typedConstGuard("a"));
attempt("typed constLoose a", () => typedConstLoose("a"));
attempt("typed plain a", () => typedPlain("a"));
attempt("typed directField a", () => typedDirectField("a"));
attempt("typed destr a", () => typedDestr("a"));
attempt("typed destrPlain a", () => typedDestrPlain("a"));
attempt("typed destrDefault a", () => typedDestrDefault("a"));
attempt("typed destrNested a", () => typedDestrNested("a"));
attempt("typed param a", () => typedParam("a"));
attempt("typed let a", () => typedLet("a"));
attempt("typed reassign a", () => typedReassign("a"));
attempt("typed reassignB a", () => typedReassignB("a"));
attempt("typed directCmp a", () => typedDirectCmp("a"));
attempt("typed directCmpNull a", () => typedDirectCmpNull("a"));
attempt("typed strictNull a", () => typedStrictNull("a"));
attempt("typed chain a", () => typedChain("a"));
attempt("typed chainBound a", () => typedChainBound("a"));
attempt("typed coalesce a", () => typedCoalesce("a"));
attempt("typed coalesceBound a", () => typedCoalesceBound("a"));
attempt("typed truthy a", () => typedTruthy("a"));
attempt("typed notTruthy a", () => typedNotTruthy("a"));
attempt("typed directTruthy a", () => typedDirectTruthy("a"));
attempt("typed bang a", () => typedBang("a"));
attempt("typed bangGuard a", () => typedBangGuard("a"));
attempt("typed in a", () => typedIn("a"));
attempt("typed typeof a", () => typedTypeof("a"));
attempt("typed retOpt a", () => typedRetOpt("a"));
attempt("typed retOptUse a", () => typedRetOptUse("a"));
attempt("typed pass a", () => typedPass("a"));
attempt("typed passBound a", () => typedPassBound("a"));
attempt("typed dotted a", () => typedDotted("a"));
attempt("typed dottedBound a", () => typedDottedBound("a"));
attempt("typed closure a", () => typedClosure("a"));
attempt("typed log a", () => typedLog("a"));
attempt("erased constGuard a", () => erasedConstGuard("a"));
attempt("erased constLoose a", () => erasedConstLoose("a"));
attempt("erased plain a", () => erasedPlain("a"));
attempt("erased directField a", () => erasedDirectField("a"));
attempt("erased destr a", () => erasedDestr("a"));
attempt("erased destrPlain a", () => erasedDestrPlain("a"));
attempt("erased destrDefault a", () => erasedDestrDefault("a"));
attempt("erased destrNested a", () => erasedDestrNested("a"));
attempt("erased param a", () => erasedParam("a"));
attempt("erased let a", () => erasedLet("a"));
attempt("erased reassign a", () => erasedReassign("a"));
attempt("erased reassignB a", () => erasedReassignB("a"));
attempt("erased directCmp a", () => erasedDirectCmp("a"));
attempt("erased directCmpNull a", () => erasedDirectCmpNull("a"));
attempt("erased strictNull a", () => erasedStrictNull("a"));
attempt("erased chain a", () => erasedChain("a"));
attempt("erased chainBound a", () => erasedChainBound("a"));
attempt("erased coalesce a", () => erasedCoalesce("a"));
attempt("erased coalesceBound a", () => erasedCoalesceBound("a"));
attempt("erased truthy a", () => erasedTruthy("a"));
attempt("erased notTruthy a", () => erasedNotTruthy("a"));
attempt("erased directTruthy a", () => erasedDirectTruthy("a"));
attempt("erased bang a", () => erasedBang("a"));
attempt("erased bangGuard a", () => erasedBangGuard("a"));
attempt("erased in a", () => erasedIn("a"));
attempt("erased typeof a", () => erasedTypeof("a"));
attempt("erased retOpt a", () => erasedRetOpt("a"));
attempt("erased retOptUse a", () => erasedRetOptUse("a"));
attempt("erased pass a", () => erasedPass("a"));
attempt("erased passBound a", () => erasedPassBound("a"));
attempt("erased dotted a", () => erasedDotted("a"));
attempt("erased dottedBound a", () => erasedDottedBound("a"));
attempt("erased closure a", () => erasedClosure("a"));
attempt("erased log a", () => erasedLog("a"));
attempt("typed constGuard missing", () => typedConstGuard("missing"));
attempt("typed constLoose missing", () => typedConstLoose("missing"));
attempt("typed plain missing", () => typedPlain("missing"));
attempt("typed directField missing", () => typedDirectField("missing"));
attempt("typed destr missing", () => typedDestr("missing"));
attempt("typed destrPlain missing", () => typedDestrPlain("missing"));
attempt("typed destrDefault missing", () => typedDestrDefault("missing"));
attempt("typed destrNested missing", () => typedDestrNested("missing"));
attempt("typed param missing", () => typedParam("missing"));
attempt("typed let missing", () => typedLet("missing"));
attempt("typed reassign missing", () => typedReassign("missing"));
attempt("typed reassignB missing", () => typedReassignB("missing"));
attempt("typed directCmp missing", () => typedDirectCmp("missing"));
attempt("typed directCmpNull missing", () => typedDirectCmpNull("missing"));
attempt("typed strictNull missing", () => typedStrictNull("missing"));
attempt("typed chain missing", () => typedChain("missing"));
attempt("typed chainBound missing", () => typedChainBound("missing"));
attempt("typed coalesce missing", () => typedCoalesce("missing"));
attempt("typed coalesceBound missing", () => typedCoalesceBound("missing"));
attempt("typed truthy missing", () => typedTruthy("missing"));
attempt("typed notTruthy missing", () => typedNotTruthy("missing"));
attempt("typed directTruthy missing", () => typedDirectTruthy("missing"));
attempt("typed bang missing", () => typedBang("missing"));
attempt("typed bangGuard missing", () => typedBangGuard("missing"));
attempt("typed in missing", () => typedIn("missing"));
attempt("typed typeof missing", () => typedTypeof("missing"));
attempt("typed retOpt missing", () => typedRetOpt("missing"));
attempt("typed retOptUse missing", () => typedRetOptUse("missing"));
attempt("typed pass missing", () => typedPass("missing"));
attempt("typed passBound missing", () => typedPassBound("missing"));
attempt("typed dotted missing", () => typedDotted("missing"));
attempt("typed dottedBound missing", () => typedDottedBound("missing"));
attempt("typed closure missing", () => typedClosure("missing"));
attempt("typed log missing", () => typedLog("missing"));
attempt("erased constGuard missing", () => erasedConstGuard("missing"));
attempt("erased constLoose missing", () => erasedConstLoose("missing"));
attempt("erased plain missing", () => erasedPlain("missing"));
attempt("erased directField missing", () => erasedDirectField("missing"));
attempt("erased destr missing", () => erasedDestr("missing"));
attempt("erased destrPlain missing", () => erasedDestrPlain("missing"));
attempt("erased destrDefault missing", () => erasedDestrDefault("missing"));
attempt("erased destrNested missing", () => erasedDestrNested("missing"));
attempt("erased param missing", () => erasedParam("missing"));
attempt("erased let missing", () => erasedLet("missing"));
attempt("erased reassign missing", () => erasedReassign("missing"));
attempt("erased reassignB missing", () => erasedReassignB("missing"));
attempt("erased directCmp missing", () => erasedDirectCmp("missing"));
attempt("erased directCmpNull missing", () => erasedDirectCmpNull("missing"));
attempt("erased strictNull missing", () => erasedStrictNull("missing"));
attempt("erased chain missing", () => erasedChain("missing"));
attempt("erased chainBound missing", () => erasedChainBound("missing"));
attempt("erased coalesce missing", () => erasedCoalesce("missing"));
attempt("erased coalesceBound missing", () => erasedCoalesceBound("missing"));
attempt("erased truthy missing", () => erasedTruthy("missing"));
attempt("erased notTruthy missing", () => erasedNotTruthy("missing"));
attempt("erased directTruthy missing", () => erasedDirectTruthy("missing"));
attempt("erased bang missing", () => erasedBang("missing"));
attempt("erased bangGuard missing", () => erasedBangGuard("missing"));
attempt("erased in missing", () => erasedIn("missing"));
attempt("erased typeof missing", () => erasedTypeof("missing"));
attempt("erased retOpt missing", () => erasedRetOpt("missing"));
attempt("erased retOptUse missing", () => erasedRetOptUse("missing"));
attempt("erased pass missing", () => erasedPass("missing"));
attempt("erased passBound missing", () => erasedPassBound("missing"));
attempt("erased dotted missing", () => erasedDotted("missing"));
attempt("erased dottedBound missing", () => erasedDottedBound("missing"));
attempt("erased closure missing", () => erasedClosure("missing"));
attempt("erased log missing", () => erasedLog("missing"));
