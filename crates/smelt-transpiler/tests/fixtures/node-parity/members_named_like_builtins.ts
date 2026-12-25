// Methods of a program's own objects under the names of built-in ones.
const own = {
  replace(x: number): string { return "replace" + x; },
  replaceAll(x: number): string { return "replaceAll" + x; },
  split(x: number): string { return "split" + x; },
  match(x: number): string { return "match" + x; },
  matchAll(x: number): string { return "matchAll" + x; },
  includes(x: number): string { return "includes" + x; },
  map(x: number): string { return "map" + x; },
  filter(x: number): string { return "filter" + x; },
  concat(x: number): string { return "concat" + x; },
  slice(x: number): string { return "slice" + x; },
  indexOf(x: number): string { return "indexOf" + x; },
  join(x: number): string { return "join" + x; },
  push(x: number): string { return "push" + x; },
  pop(x: number): string { return "pop" + x; },
  shift(x: number): string { return "shift" + x; },
  test(x: number): string { return "test" + x; },
  exec(x: number): string { return "exec" + x; },
  trim(x: number): string { return "trim" + x; },
  padStart(x: number): string { return "padStart" + x; },
  toUpperCase(x: number): string { return "toUpperCase" + x; },
  charAt(x: number): string { return "charAt" + x; },
  charCodeAt(x: number): string { return "charCodeAt" + x; },
  at(x: number): string { return "at" + x; },
  find(x: number): string { return "find" + x; },
  some(x: number): string { return "some" + x; },
  every(x: number): string { return "every" + x; },
  reduce(x: number): string { return "reduce" + x; },
  forEach(x: number): string { return "forEach" + x; },
  sort(x: number): string { return "sort" + x; },
  reverse(x: number): string { return "reverse" + x; },
  flat(x: number): string { return "flat" + x; },
  flatMap(x: number): string { return "flatMap" + x; },
  fill(x: number): string { return "fill" + x; },
  keys(x: number): string { return "keys" + x; },
  values(x: number): string { return "values" + x; },
  entries(x: number): string { return "entries" + x; },
  get(x: number): string { return "get" + x; },
  set(x: number): string { return "set" + x; },
  has(x: number): string { return "has" + x; },
  delete(x: number): string { return "delete" + x; },
  add(x: number): string { return "add" + x; },
  clear(x: number): string { return "clear" + x; },
  then(x: number): string { return "then" + x; },
  catch(x: number): string { return "catch" + x; },
  finally(x: number): string { return "finally" + x; },
  call(x: number): string { return "call" + x; },
  apply(x: number): string { return "apply" + x; },
  bind(x: number): string { return "bind" + x; },
  toString(x: number): string { return "toString" + x; },
  valueOf(x: number): string { return "valueOf" + x; },
  toFixed(x: number): string { return "toFixed" + x; },
  getTime(x: number): string { return "getTime" + x; },
  startsWith(x: number): string { return "startsWith" + x; },
  repeat(x: number): string { return "repeat" + x; },
  search(x: number): string { return "search" + x; },
  localeCompare(x: number): string { return "localeCompare" + x; },
  substring(x: number): string { return "substring" + x; },
  splice(x: number): string { return "splice" + x; },
  unshift(x: number): string { return "unshift" + x; },
  lastIndexOf(x: number): string { return "lastIndexOf" + x; },
  normalize(x: number): string { return "normalize" + x; },
  append(x: number): string { return "append" + x; },
  log(x: number): string { return "log" + x; },
  now(x: number): string { return "now" + x; },
  parse(x: number): string { return "parse" + x; },
  stringify(x: number): string { return "stringify" + x; },
  next(x: number): string { return "next" + x; },
};
class Own {
  replace(x: number): string { return "class replace" + x; }
  replaceAll(x: number): string { return "class replaceAll" + x; }
  split(x: number): string { return "class split" + x; }
  match(x: number): string { return "class match" + x; }
  matchAll(x: number): string { return "class matchAll" + x; }
  includes(x: number): string { return "class includes" + x; }
  map(x: number): string { return "class map" + x; }
  filter(x: number): string { return "class filter" + x; }
  concat(x: number): string { return "class concat" + x; }
  slice(x: number): string { return "class slice" + x; }
  indexOf(x: number): string { return "class indexOf" + x; }
  join(x: number): string { return "class join" + x; }
  push(x: number): string { return "class push" + x; }
  pop(x: number): string { return "class pop" + x; }
  shift(x: number): string { return "class shift" + x; }
  test(x: number): string { return "class test" + x; }
  exec(x: number): string { return "class exec" + x; }
  trim(x: number): string { return "class trim" + x; }
  padStart(x: number): string { return "class padStart" + x; }
  toUpperCase(x: number): string { return "class toUpperCase" + x; }
  charAt(x: number): string { return "class charAt" + x; }
  charCodeAt(x: number): string { return "class charCodeAt" + x; }
  at(x: number): string { return "class at" + x; }
  find(x: number): string { return "class find" + x; }
  some(x: number): string { return "class some" + x; }
  every(x: number): string { return "class every" + x; }
  reduce(x: number): string { return "class reduce" + x; }
  forEach(x: number): string { return "class forEach" + x; }
  sort(x: number): string { return "class sort" + x; }
  reverse(x: number): string { return "class reverse" + x; }
  flat(x: number): string { return "class flat" + x; }
  flatMap(x: number): string { return "class flatMap" + x; }
  fill(x: number): string { return "class fill" + x; }
  keys(x: number): string { return "class keys" + x; }
  values(x: number): string { return "class values" + x; }
  entries(x: number): string { return "class entries" + x; }
  get(x: number): string { return "class get" + x; }
  set(x: number): string { return "class set" + x; }
  has(x: number): string { return "class has" + x; }
  delete(x: number): string { return "class delete" + x; }
  add(x: number): string { return "class add" + x; }
  clear(x: number): string { return "class clear" + x; }
  then(x: number): string { return "class then" + x; }
  catch(x: number): string { return "class catch" + x; }
  finally(x: number): string { return "class finally" + x; }
  call(x: number): string { return "class call" + x; }
  apply(x: number): string { return "class apply" + x; }
  bind(x: number): string { return "class bind" + x; }
  valueOf(x: number): string { return "class valueOf" + x; }
  toFixed(x: number): string { return "class toFixed" + x; }
  getTime(x: number): string { return "class getTime" + x; }
  startsWith(x: number): string { return "class startsWith" + x; }
  repeat(x: number): string { return "class repeat" + x; }
  search(x: number): string { return "class search" + x; }
  localeCompare(x: number): string { return "class localeCompare" + x; }
  substring(x: number): string { return "class substring" + x; }
  splice(x: number): string { return "class splice" + x; }
  unshift(x: number): string { return "class unshift" + x; }
  lastIndexOf(x: number): string { return "class lastIndexOf" + x; }
  normalize(x: number): string { return "class normalize" + x; }
  append(x: number): string { return "class append" + x; }
  log(x: number): string { return "class log" + x; }
  now(x: number): string { return "class now" + x; }
  parse(x: number): string { return "class parse" + x; }
  stringify(x: number): string { return "class stringify" + x; }
  next(x: number): string { return "class next" + x; }
}
const made = new Own();
console.log(own.replace(1), made.replace(2));
console.log(own.replaceAll(1), made.replaceAll(2));
console.log(own.split(1), made.split(2));
console.log(own.match(1), made.match(2));
console.log(own.matchAll(1), made.matchAll(2));
console.log(own.includes(1), made.includes(2));
console.log(own.map(1), made.map(2));
console.log(own.filter(1), made.filter(2));
console.log(own.concat(1), made.concat(2));
console.log(own.slice(1), made.slice(2));
console.log(own.indexOf(1), made.indexOf(2));
console.log(own.join(1), made.join(2));
console.log(own.push(1), made.push(2));
console.log(own.pop(1), made.pop(2));
console.log(own.shift(1), made.shift(2));
console.log(own.test(1), made.test(2));
console.log(own.exec(1), made.exec(2));
console.log(own.trim(1), made.trim(2));
console.log(own.padStart(1), made.padStart(2));
console.log(own.toUpperCase(1), made.toUpperCase(2));
console.log(own.charAt(1), made.charAt(2));
console.log(own.charCodeAt(1), made.charCodeAt(2));
console.log(own.at(1), made.at(2));
console.log(own.find(1), made.find(2));
console.log(own.some(1), made.some(2));
console.log(own.every(1), made.every(2));
console.log(own.reduce(1), made.reduce(2));
console.log(own.forEach(1), made.forEach(2));
console.log(own.sort(1), made.sort(2));
console.log(own.reverse(1), made.reverse(2));
console.log(own.flat(1), made.flat(2));
console.log(own.flatMap(1), made.flatMap(2));
console.log(own.fill(1), made.fill(2));
console.log(own.keys(1), made.keys(2));
console.log(own.values(1), made.values(2));
console.log(own.entries(1), made.entries(2));
console.log(own.get(1), made.get(2));
console.log(own.set(1), made.set(2));
console.log(own.has(1), made.has(2));
console.log(own.delete(1), made.delete(2));
console.log(own.add(1), made.add(2));
console.log(own.clear(1), made.clear(2));
console.log(own.then(1), made.then(2));
console.log(own.catch(1), made.catch(2));
console.log(own.finally(1), made.finally(2));
console.log(own.call(1), made.call(2));
console.log(own.apply(1), made.apply(2));
console.log(own.bind(1), made.bind(2));
console.log(own.valueOf(1), made.valueOf(2));
console.log(own.toFixed(1), made.toFixed(2));
console.log(own.getTime(1), made.getTime(2));
console.log(own.startsWith(1), made.startsWith(2));
console.log(own.repeat(1), made.repeat(2));
console.log(own.search(1), made.search(2));
console.log(own.localeCompare(1), made.localeCompare(2));
console.log(own.substring(1), made.substring(2));
console.log(own.splice(1), made.splice(2));
console.log(own.unshift(1), made.unshift(2));
console.log(own.lastIndexOf(1), made.lastIndexOf(2));
console.log(own.normalize(1), made.normalize(2));
console.log(own.append(1), made.append(2));
console.log(own.log(1), made.log(2));
console.log(own.now(1), made.now(2));
console.log(own.parse(1), made.parse(2));
console.log(own.stringify(1), made.stringify(2));
console.log(own.next(1), made.next(2));
