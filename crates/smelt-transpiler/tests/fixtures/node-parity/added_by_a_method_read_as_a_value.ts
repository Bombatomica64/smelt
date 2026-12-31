export {};
interface Size { width: number; height: number }
class Marker { mark: (o: unknown) => void = (o) => { (o as Record<string, unknown>)["unit"] = "cm"; }; }
const held: { inner: { list: ((o: unknown) => void)[] } } = { inner: { list: [new Marker().mark] } };
function report(size: Size): void {
  [size].map(held.inner.list[0]!);
  for (const key of Object.keys(size) as (keyof Size)[]) console.log(key, size[key]);
}
report({ width: 1, height: 2 });
