// The union names an alias declared further down.
interface Layout {
  measure: Measure<{ unit: Unit } | { size: number }>;
}
type Measure<Extra> = (text: string, extra: Extra) => string;
type Unit = "em" | "px";

const layout: Layout = {
  measure: (text, extra) => ("unit" in extra ? text + extra.unit : text + extra.size.toFixed(1)),
};
console.log(layout.measure("a", { unit: "px" }), layout.measure("b", { size: 2 }));
