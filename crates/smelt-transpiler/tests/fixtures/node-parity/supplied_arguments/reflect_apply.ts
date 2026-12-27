function inner(x?: any, y: any = "dy") {
  return `${arguments.length} ${x} ${y}`;
}
console.log(Reflect.apply(inner, null, []), Reflect.apply(inner, null, [undefined]));
export {};
