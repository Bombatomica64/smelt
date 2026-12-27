function inner(x?: any, y: any = "dy") {
  return `${arguments.length} ${x} ${y}`;
}
function outer(...a: any[]) {
  return inner(...a);
}
console.log(outer(), outer(undefined), outer(1, undefined), outer(1, null), outer(1, 2, 3));
function viaArgs() {
  return inner.apply(null, arguments as any);
}
console.log((viaArgs as any)(), (viaArgs as any)(undefined), (viaArgs as any)(1, 2, 3));
export {};
