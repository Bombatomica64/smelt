console.log(((x?: string, ...r: string[]) => `${x} ${r.length}`)(..."abc"));
function f(...r: string[]) {
  return r.length;
}
console.log(f(..."abé"), f(...new Set(["x"]), ..."yz"));
export {};
