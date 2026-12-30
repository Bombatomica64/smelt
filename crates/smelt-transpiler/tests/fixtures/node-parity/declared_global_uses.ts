import seven, { Panel, arrow, box, called, chosen, lazy, sized, text } from "./uses.ts";
function show(): void {
  const panel = new Panel();
  console.log(called, text, JSON.stringify(box), lazy.width(), lazy.size, sized(), sized(1), arrow(), seven, chosen);
  console.log(panel.width, panel.unit, panel.text, panel.height, panel.area(), Panel.start, Panel.label);
}
show();
globalThis.size = 5;
globalThis.unit = "em";
show();
export {};
