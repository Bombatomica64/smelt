function t(s: string): any {
  console.log("ev", s);
  return s;
}
async function as(a = t("aa")) {
  return a;
}
const p = as();
console.log("after");
p.then(console.log);
function* gen(a = t("ga")) {
  yield a;
}
const it = gen();
console.log("made");
console.log([...it]);
export {};
