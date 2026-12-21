async function ok(n: number): Promise<number> { return n; }
async function bad(n: number): Promise<number> { throw new Error("boom" + n); }
class Api {
  base = 100;
  async get(n: number): Promise<number> { return this.base + n; }
  async fail(n: number): Promise<number> { throw new Error("api" + (this.base + n)); }
}
const api = new Api();
const fns: Array<(n: number) => Promise<number>> = [ok, bad, api.get.bind(api), api.fail.bind(api)];
const settled = await Promise.allSettled(fns.map((fn) => fn(4)));
console.log(settled.map((r) => r.status === "fulfilled" ? String(r.value) : "x:" + (r.reason as Error).message).join(" "));
const direct = await Promise.allSettled([ok(1), bad(2), bad(3)]);
console.log(direct.map((r) => r.status).join(" "));
const caught = await Promise.all([ok(1), bad(5), bad(6)]).then((v) => v.join(","), (e: Error) => "caught " + e.message);
const caught2 = await Promise.all([ok(1), bad(5), bad(6)]).catch((e: Error) => [-1, -2, e.message.length] as [number, number, number]);
console.log(caught, caught2.join(","));
const all2 = await Promise.all(fns.slice(0, 1).concat([api.get.bind(api)]).map((fn) => fn(2)));
console.log(all2.join(","));
try { await Promise.all([bad(7), ok(8)]); } catch (e) { console.log("all rejected", (e as Error).message); }
const raced = await Promise.race([bad(9), ok(10)]).catch((e: Error) => -9);
console.log(raced);
const anyOf = await Promise.any([bad(11), ok(12), bad(13)]);
console.log(anyOf);
try { await Promise.any([bad(14), bad(15)]); } catch (e) { console.log("any", (e as AggregateError).errors.length); }
const order: string[] = [];
const p1 = ok(1).then((v) => { order.push("then" + v); return v; });
const combined = Promise.allSettled([p1, bad(16)]);
order.push("sync");
await combined;
console.log(order.join(" "));
const listed: Promise<number>[] = [bad(20), ok(21), bad(22)];
const fromList = await Promise.allSettled(listed);
console.log(fromList.map((r) => r.status === "rejected" ? (r.reason as Error).message : r.value).join(" "));
const allList = await Promise.all(listed).catch((e: Error) => [0, 0, e.message.length]);
console.log(allList.join(","));
const slow = (n: number): Promise<number> => new Promise<number>((resolve) => setTimeout(() => resolve(n), 5));
const pending = await Promise.allSettled([slow(31), bad(32)]);
console.log(pending.map((r) => r.status).join(" "));
const pendingAll = await Promise.all([slow(33), bad(34)]).catch((e: Error) => [e.message.length, 0]);
console.log(pendingAll.join(","));
const pendingList: Promise<number>[] = [slow(35), bad(36)];
const pendingSettled = await Promise.allSettled(pendingList);
console.log(pendingSettled.map((r) => r.status).join(" "));
