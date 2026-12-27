const o = {
  k(a?: number) {
    return arguments.length;
  },
};
console.log(o.k(), o.k(undefined), o.k(3));
export {};
