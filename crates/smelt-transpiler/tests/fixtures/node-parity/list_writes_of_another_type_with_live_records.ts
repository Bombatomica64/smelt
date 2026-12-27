/** The same writes in a program that sees its records through several names. */
type Rec = { name: string; n?: number };
const values: any[] = [5, "text", null, { n: 1 }, [1, [2]], { name: "ok" }, undefined, { name: "x", extra: true }];
function writes(make: () => any, label: string): void {
  for (const value of values) {
    const seen: string[] = [];
    const run = (write: (a: any) => unknown): void => { const a = make(); try { write(a); seen.push(JSON.stringify(a)); } catch (e) { seen.push((e as Error).name + ": " + (e as Error).message); } };
    run((a) => a.push(value));
    run((a) => a.unshift(value));
    run((a) => a.splice(1, 1, value));
    run((a) => a.fill(value));
    run((a) => { a[0] = value; });
    run((a) => { a[3] = value; });
    run((a) => { a.length = 3; a[2] = value; });
    run((a) => a.push.call(a, value));
    run((a) => a.push.apply(a, [value]));
    run((a) => a.splice.call(a, 0, 0, value));
    run((a) => { a.push(value); a.push(value); a.pop(); });
    console.log(label, JSON.stringify(value), seen.join(" | "));
  }
}
const records = (): Rec[] => [{ name: "a" }, { name: "b" }];
const numbers = (): number[] => [1, 2];
const lists = (): number[][] => [[1], [2, 3]];
writes(records, "records"); writes(numbers, "numbers"); writes(lists, "lists");
const texts = (): string[] => ["a", "b"]; writes(texts, "texts");
// The first name still reads what it had.
const recs = records(), nums = numbers(), rows = lists(), r: any = recs, m: any = nums, l: any = rows;
r.push(5); m.push("x"); l.push(null);
console.log(recs[0].name, recs[1].name, nums[0] + nums[1], rows[1][1], r.length, m.length, l.length);
r[0].name = "z"; console.log(r[0].name, JSON.stringify(r));
class K { static v = 1; }
interface V { v: number }
const held: any = K; const back: V = held; const live: any = recs[1]; live.more = 1; console.log(back.v, JSON.stringify(recs[1]), JSON.stringify(live));
export {};
