// Reads of module bindings that are still `undefined`, in contexts JavaScript
// defines on `undefined` and Smelt lowers as Node does. None is proven
// assigned, and none is refused.
function show(): void {
  console.log(typeof x, typeof s, typeof o);
  console.log(x === undefined, x !== undefined, x == null, s != null, o === undefined);
  console.log(`${x}|${s}|${o}`, String(x), String(s));
  console.log(x, s, o, b);
  console.log(x + 1, x - 1, x * 2, x / 2, x % 2, x > 0, x <= 1, x | 0);
  console.log(x + "a", "a" + s, s + "!");
  console.log(!x, !s, !o, x ? 1 : 2, x ?? 7, s || "d", (o ?? { a: 9 }).a, b || true);
  if (s) { console.log("set"); } else { console.log("unset"); }
  try { console.log(o.a); } catch (error) { console.log(error instanceof TypeError, (error as Error).message); }
  try { console.log(arr[0]); } catch (error) { console.log((error as Error).message); }
  try { console.log(s.length); } catch (error) { console.log((error as Error).message); }
}
function bump(): void {
  count++;
  total += 1;
  console.log(count, total);
}
show();
bump();
var x: number = 5;
var s: string = "t";
var o: { a: number } = { a: 1 };
var b: boolean = true;
var arr: number[] = [1];
var count: number = 0;
var total: number = 0;
show();
