class Shape { side: number = 1; name: string = "s"; area(): number { return this.side * this.side; } label(): string { return `${this.side}/${this.name}`; } }
class Square extends Shape { corner: number | undefined = undefined; }
function put(target: any, key: string, value: any): void { target[key] = value; }
const square = new Square();
put(square, "side", "wide");
console.log(square.side, square.label(), JSON.stringify(square));
put(square, "side", 3);
console.log(square.area());
put(square, "corner", "none");
console.log(square.corner, square.corner === undefined);
