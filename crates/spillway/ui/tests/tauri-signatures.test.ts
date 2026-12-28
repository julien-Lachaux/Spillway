import { readFileSync } from "node:fs";
import ts from "typescript";
import { expect, test } from "vitest";

/**
 * The view reaches the core through the commands the Tauri shell declares. Tauri drops an argument
 * its command does not declare, without a word, and no other test runs the two together: the
 * declarations are compared here with the types of what the view sends.
 */

const CLIENT = "src/data/tauri.ts";
const SHELL = "../src-tauri/src/main.rs";

/** The arguments of a command: whether each one may be left out, or be null. */
type Arguments = Record<string, "required" | "optional">;

/** What the shell declares: in its `commands!` block, one command per line, then those it answers itself. */
function declared(source: string): Map<string, Arguments> {
  const block = source.split("\ncommands! {\n")[1]?.split("\n}")[0] ?? "";
  const commands = new Map<string, Arguments>();
  for (const line of block.split("\n").filter((l) => l.trim() !== "")) {
    const [, name, list] = /^\s*(\w+)\((.*)\);$/.exec(line) ?? [];
    if (name === undefined || list === undefined) throw new Error(`not a command: ${line}`);
    const args = list === "" ? [] : list.split(", ").map((arg) => arg.split(": "));
    commands.set(
      name,
      Object.fromEntries(
        args.map(([key, type]) => [key, type?.startsWith("Option<") ? "optional" : "required"]),
      ),
    );
  }
  for (const [, name, list] of source.matchAll(/#\[tauri::command\]\nasync fn (\w+)\(([^)]*)\)/g)) {
    // The rest is given by Tauri, not by the view.
    const args = list!.split(", ").filter((arg) => /: (bool|String)$/.test(arg));
    commands.set(name!, Object.fromEntries(args.map((arg) => [arg.split(":")[0], "required" as const])));
  }
  return commands;
}

/** What the view sends: the type of the arguments of each `call("command", { ... })`. */
function sent(): Map<string, Arguments> {
  const program = ts.createProgram([CLIENT], {
    strict: true,
    exactOptionalPropertyTypes: false,
    noEmit: true,
    skipLibCheck: true,
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext,
    moduleResolution: ts.ModuleResolutionKind.Bundler,
    types: [],
  });
  const types = program.getTypeChecker();
  const source = program.getSourceFile(CLIENT);
  if (source === undefined) throw new Error("the client cannot be read");

  const empty = ts.TypeFlags.Undefined | ts.TypeFlags.Null;
  const commands = new Map<string, Arguments>();

  function read(value: ts.Expression): Arguments {
    const type = types.getTypeAtLocation(value);
    const shapes = type.isUnion() ? type.types : [type];
    const args: Arguments = {};
    for (const name of new Set(shapes.flatMap((s) => s.getProperties().map((p) => p.name)))) {
      const always = shapes.every((shape) => {
        const property = shape.getProperty(name);
        if (property === undefined || property.flags & ts.SymbolFlags.Optional) return false;
        const held = types.getTypeOfSymbolAtLocation(property, value);
        return !(held.isUnion() ? held.types : [held]).some((t) => t.flags & empty);
      });
      args[name] = always ? "required" : "optional";
    }
    return args;
  }

  function visit(node: ts.Node): void {
    if (ts.isCallExpression(node) && node.expression.getText() === "call") {
      const [command, value] = node.arguments;
      if (command === undefined || !ts.isStringLiteral(command)) {
        throw new Error(`the command has no fixed name: ${node.getText()}`);
      }
      commands.set(command.text, value === undefined ? {} : read(value));
    }
    ts.forEachChild(node, visit);
  }
  visit(source);
  return commands;
}

/** Why the view and the shell would not understand each other, one line per argument. */
function mismatches(view: Map<string, Arguments>, shell: Map<string, Arguments>): string[] {
  const found: string[] = [];
  for (const [command, args] of view) {
    const known = shell.get(command) ?? {};
    for (const [name, state] of Object.entries(args)) {
      if (!(name in known)) found.push(`${command}: the shell drops \`${name}\``);
      else if (state === "optional" && known[name] === "required") {
        found.push(`${command}: the shell requires \`${name}\`, which the view may leave out`);
      }
    }
    for (const name of Object.keys(known)) {
      if (!(name in args)) found.push(`${command}: the view never sends \`${name}\``);
    }
  }
  return found;
}

const source = readFileSync(SHELL, "utf8");
const view = sent();

test("the shell declares the arguments the view sends, command by command", () => {
  // Spread arguments are read too, with what they may leave out.
  expect(view.get("task_approve")).toEqual({
    orchestrator: "required",
    task: "required",
    repository: "optional",
    passphrase: "optional",
  });
  expect(mismatches(view, declared(source))).toEqual([]);
});

test("a forgotten, renamed or stricter argument is named", () => {
  const change = (from: string, to: string) => {
    expect(source.includes(from), from).toBe(true);
    return mismatches(view, declared(source.replace(from, to)));
  };
  expect(change("task: String, title: String, commit: String);", "task: String, title: String);")).toEqual([
    "task_publish: the shell drops `commit`",
  ]);
  expect(change("github_app_check(client_id: String)", "github_app_check(client: String)")).toEqual([
    "github_app_check: the shell drops `client_id`",
    "github_app_check: the view never sends `client`",
  ]);
  expect(change("provider: Option<String>", "provider: String")).toEqual([
    "provider_test: the shell requires `provider`, which the view may leave out",
  ]);
});
