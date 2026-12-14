import { writeFile } from "node:fs/promises";

const directory = new URL("../docs/images/brand/", import.meta.url);
const light = ["#1d2024", "#4a5157", "#d2462a"];
const dark = ["#eceef0", "#aab2b9", "#e5553a"];
const mono = Array(3).fill("currentColor");

// JetBrains Mono Medium outlines, 1000 units/em. License in docs/stylesheets/fonts.
const letters = [
  "M303 -10Q229 -10 176 15Q123 39 94 85Q65 130 65 193H172Q172 143 207 115Q242 86 304 86Q362 86 395 114Q428 142 428 191Q428 232 405 262Q383 292 341 303L249 330Q169 353 125 408Q82 464 82 541Q82 601 109 646Q136 691 186 716Q236 741 304 741Q404 741 465 687Q525 633 526 542H418Q418 590 388 618Q357 645 302 645Q249 645 219 620Q189 594 189 548Q189 507 212 477Q234 447 276 435L369 407Q449 385 492 329Q535 273 535 195Q535 134 506 87Q477 41 425 16Q373 -10 303 -10Z",
  "M83 0V730H287Q359 730 412 702Q465 675 495 625Q524 575 524 507V224Q524 157 495 106Q465 55 412 28Q359 0 287 0ZM191 98H287Q347 98 381 132Q416 165 416 224V507Q416 565 381 598Q347 632 287 632H191Z",
  "M94 0V730H523V634H200V427H488V332H200V96H523V0Z",
];

function paths([ink, muted, accent]) {
  return `<path fill="${muted}" d="M2 7.5h2v-5h4v1h2v-2h4v1h-3v2H7v-1H5v5H2zM2 8.5h2v5h4v-1h2v2h4v-1h-3v-2H7v1H5v-5H2zM12.5.5h3v3h-3zM12.5 12.5h3v3h-3z"/>
<path fill="${accent}" d="M2 7.5h4v-2h3v3h2v-1h3v1h-2v1H8v-3H7v2H2zM12.5 6.5h3v3h-3z"/>
<path fill="${ink}" d="M.5 6.5h3v3h-3z"/>`;
}

async function save(name, width, height, contents) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">
${contents}
</svg>\n`;
  await writeFile(new URL(name + ".svg", directory), svg);
}

for (const [suffix, palette] of [["", light], ["-dark", dark], ["-mono", mono]]) {
  const mark = paths(palette);
  await save("mark" + suffix, 16, 16, mark);
  const word = letters.map((d, i) => `<path transform="translate(${i * 600})" d="${d}"/>`).join("\n");
  await save("logo" + suffix, 200, 96, `<g transform="translate(16 16) scale(4)">${mark}</g>
<g fill="${palette[0]}" transform="translate(98 65) scale(.04655 -.04655)">${word}</g>`);
}

await save("favicon", 16, 16, `<style>@media(prefers-color-scheme:dark){#light{display:none}#dark{display:block}}</style>
<g id="light">${paths(light)}</g>
<g id="dark" display="none">${paths(dark)}</g>`);
