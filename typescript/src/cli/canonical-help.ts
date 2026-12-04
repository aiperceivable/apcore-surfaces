/**
 * Canonical help formatter — clap/GNU-style output shared across the
 * apcore-cli SDK family (TS, Python, Rust).
 *
 * Conventions:
 *   - Description before Usage
 *   - `Usage: <prog> [OPTIONS] [COMMAND]` (uppercase)
 *   - `Commands:` section before `Options:`
 *   - `<UPPER>` placeholders
 *   - `[default: VALUE]` (brackets, no quotes)
 *   - `-h, --help` → "Print help", `-V, --version` → "Print version"
 *   - Long-only options indented 4 extra spaces so `--long` aligns with
 *     `-s, --long` rows
 */

import type { Command, Help, Option } from "commander";
import { padTerminalText, terminalColumns, terminalWidth, wrapTerminalText } from "./terminal-layout.js";

type HelpTextSection =
  | string
  | ((ctx: { error: boolean; command: Command }) => string);

interface CommandHelpTextBag {
  beforeAll?: HelpTextSection;
  before?: HelpTextSection;
  after?: HelpTextSection;
  afterAll?: HelpTextSection;
}

function resolveHelpText(cmd: Command, section: keyof CommandHelpTextBag): string {
  const bag = (cmd as unknown as { _helpText?: CommandHelpTextBag })._helpText;
  const v = bag?.[section];
  if (typeof v === "function") return v({ error: false, command: cmd });
  return v ?? "";
}

function uppercasePlaceholders(flags: string): string {
  return flags
    .replace(/<([a-zA-Z0-9_-]+)>/g, (_, name) => `<${name.toUpperCase()}>`)
    .replace(/\[([a-zA-Z0-9_-]+)\]/g, (_, name) => `[${name.toUpperCase()}]`);
}

function optionTerm(opt: Option): string {
  const flags = uppercasePlaceholders(opt.flags);
  // Align long-only options with short+long rows: "  -s, --long" vs "      --long"
  if (!opt.short && flags.startsWith("--")) return "    " + flags;
  return flags;
}

function optionDescription(opt: Option): string {
  let desc = opt.description;
  const d = opt.defaultValue;
  // An empty array is the "collect into a list" default of a repeatable
  // option. `String([])` is `""`, so without this case it renders as the
  // meaningless `[default: ]` — the same reason `""` itself is filtered.
  const isEmptyArray = Array.isArray(d) && d.length === 0;
  if (d !== undefined && d !== false && d !== "" && d !== null && !isEmptyArray) {
    desc = `${desc} [default: ${String(d)}]`;
  }
  return desc;
}

/**
 * Move `-h, --help` and `-V, --version` to the end of the options list so
 * they always render last (clap convention), regardless of registration
 * order inside `createCli`.
 */
function reorderHelpVersionLast(opts: readonly Option[]): Option[] {
  const helpOpts: Option[] = [];
  const versionOpts: Option[] = [];
  const rest: Option[] = [];
  for (const o of opts) {
    if (o.long === "--help") helpOpts.push(o);
    else if (o.long === "--version") versionOpts.push(o);
    else rest.push(o);
  }
  return [...rest, ...helpOpts, ...versionOpts];
}

function formatHelpRows(rows: ReadonlyArray<readonly [string, string]>, termWidth: number, columns: number): string {
  const indent = "  ";
  const descriptionColumn = termWidth + 4;
  return rows.flatMap(([term, description]) => {
    if (!description || terminalWidth(term) > termWidth || columns - descriptionColumn < 12) {
      const label = term.trimStart();
      const labelIndent = indent + " ".repeat(term.length - label.length);
      const labelLines = wrapTerminalText(label, columns - labelIndent.length).map((line) => labelIndent + line);
      return description
        ? [...labelLines, ...wrapTerminalText(description, columns - 4).map((line) => line ? "    " + line : "")]
        : labelLines;
    }
    return wrapTerminalText(description, columns - descriptionColumn).map((line, index) =>
      line ? (index === 0 ? indent + padTerminalText(term, termWidth) + "  " : " ".repeat(descriptionColumn)) + line : "",
    );
  }).join("\n");
}

export function canonicalFormatHelp(cmd: Command, helper: Help): string {
  const sections: string[] = [];
  const columns = terminalColumns(helper.helpWidth);

  const beforeAll = resolveHelpText(cmd, "beforeAll");
  if (beforeAll) sections.push(beforeAll);

  const desc = cmd.description();
  if (desc) sections.push(wrapTerminalText(desc, columns).join("\n"));

  const before = resolveHelpText(cmd, "before");
  if (before) sections.push(before);

  const visibleOpts = reorderHelpVersionLast(helper.visibleOptions(cmd));
  const visibleCmds = helper.visibleCommands(cmd);
  const args = (cmd as unknown as {
    registeredArguments?: Array<{ name: () => string; required: boolean }>;
  }).registeredArguments ?? [];

  let usage = `Usage: ${cmd.name()}`;
  if (visibleOpts.length > 0) usage += " [OPTIONS]";
  for (const a of args) {
    const n = a.name().toUpperCase();
    usage += a.required ? ` <${n}>` : ` [${n}]`;
  }
  if (visibleCmds.length > 0) usage += " [COMMAND]";
  const usageLines = terminalWidth(usage) <= columns ? [usage] : wrapTerminalText(usage, columns - 2);
  sections.push(usageLines.map((line, index) => index ? "  " + line : line).join("\n"));

  const commands = visibleCmds.map((sub) => [sub.name(), helper.subcommandDescription(sub)] as const);
  const options = visibleOpts.map((opt) => [optionTerm(opt), optionDescription(opt)] as const);
  const longestTerm = Math.max(0, ...commands.concat(options).map(([term]) => terminalWidth(term)));
  const termWidth = Math.min(longestTerm, Math.max(0, columns - 20));
  if (commands.length > 0) sections.push("Commands:\n" + formatHelpRows(commands, termWidth, columns));
  if (options.length > 0) sections.push("Options:\n" + formatHelpRows(options, termWidth, columns));

  const after = resolveHelpText(cmd, "after");
  if (after) sections.push(after);

  const afterAll = resolveHelpText(cmd, "afterAll");
  if (afterAll) sections.push(afterAll);

  return sections.join("\n\n") + "\n";
}
