// Run as a real child of the PTY, not inside Electron.
import { createInterface } from "node:readline";

const scenario = process.argv[2] ?? "";
const input = createInterface({ input: process.stdin, terminal: false });
function paint(rgb: string, text = "") {
  process.stdout.write(`\x1b[H\x1b[48;2;${rgb}m \x1b[0m${text}`);
}

switch (scenario) {
  case "output":
    process.stdout.write("Koma 端末\r\n");
    // Kitty graphics: one RGBA pixel.
    process.stdout.write("\x1b_Ga=T,f=32,s=1,v=1,i=42;AQID/w==\x1b\\");
    break;
  case "input":
    paint("253;17;19", " https://example.com ");
    input.once("line", (line) => {
      if (line !== "ok") throw new Error(`Unexpected IME input: ${line}`);
      paint("100;17;19");
      input.once("line", (next) => {
        if (next !== "ok") throw new Error(`Unexpected Palette input: ${next}`);
        paint("42;17;19");
      });
    });
    break;
  case "focus":
    paint("77;88;99");
    input.once("line", (line) => {
      if (line !== "hi") throw new Error(`Unexpected focused input: ${line}`);
      paint("11;22;33");
    });
    break;
  default:
    throw new Error(`Unknown PTY scenario: ${scenario}`);
}
