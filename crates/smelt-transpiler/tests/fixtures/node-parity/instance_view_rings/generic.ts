// A generic record that holds itself.
interface Chain<T> { value: T; rest?: Chain<T> }
class Node1<T> { rest?: Node1<T>; constructor(public value: T) {} }
const one = new Node1<number>(1);
one.rest = one;
interface Tail { value: number; rest?: Tail }
const tail: Tail = { value: 4 };
tail.rest = tail;
const chain: Chain<number> = tail;
chain.rest!.value = 5;
console.log(tail.value, chain.rest === chain, chain.value);
export {};
