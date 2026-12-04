import stringWidth from "string-width";
import wrapAnsi from "wrap-ansi";

export { stringWidth as terminalWidth };

/** Commander can supply the width of the output stream selected for help. */
export function terminalColumns(columns = process.stdout.columns): number {
  return Number.isInteger(columns) && columns >= 8 ? columns : 80;
}

export function wrapTerminalText(text: string, columns: number): string[] {
  return wrapAnsi(text, Math.max(1, columns), { hard: true }).split("\n");
}

export function padTerminalText(text: string, columns: number): string {
  return text + " ".repeat(Math.max(0, columns - stringWidth(text)));
}
