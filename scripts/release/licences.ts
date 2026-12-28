// Writes the licences of the third-party software that a release ships: the crates linked into the
// five binaries and the desktop application, on every target, the Rust standard library, and the npm
// packages of the view, fonts included. Fails when a package has no licence text, or when an npm
// package is under a licence that is not allowed (cargo-deny checks those of the crates).
// Needs `cargo`, and the packages of the view: `npm ci --omit=dev` in crates/spillway/ui.
// usage: node scripts/release/licences.ts <output>
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

export interface Package {
  name: string;
  version: string;
  licence: string;
  repository: string | null;
  url: string;
  dir: string;
}

const root = join(import.meta.dirname, "../..");
const manifests = ["Cargo.toml", "crates/spillway/src-tauri/Cargo.toml"];
// Those of the CI's `release native` job.
const targets = [
  "x86_64-unknown-linux-gnu",
  "aarch64-unknown-linux-gnu",
  "x86_64-pc-windows-msvc",
  "aarch64-pc-windows-msvc",
];
// Those of .github/deny.toml that the view uses, the short BSD ones, and the licence of the fonts.
const npmLicences = ["Apache-2.0", "MIT", "ISC", "0BSD", "BSD-2-Clause", "BSD-3-Clause", "OFL-1.1"];

const clean = (text: string) => text.replaceAll("\r\n", "\n").trim();

/** Whether an SPDX expression can be met with the allowed licences. Parentheses are not read: an
 * expression that has some is refused, unless they are around the whole. */
export function allowed(expression: string, licences: readonly string[]): boolean {
  return expression
    .replace(/^\((.*)\)$/, "$1")
    .split(" OR ")
    .some((choice) => choice.split(" AND ").every((licence) => licences.includes(licence)));
}

/** The licence and notice files of a package. `vendor/` holds sources that are not built here. */
export function textsIn(dir: string): string[] {
  const texts = readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && /^(un)?(licen[cs]e|copying|copyright|notice)/i.test(entry.name))
    .filter((entry) => !/\.(rs|[cm]?[jt]s|ya?ml|json|toml|spdx)$/i.test(entry.name))
    .map((entry) => join(entry.parentPath, entry.name))
    .filter((file) => !/[\\/](vendor|node_modules|\.github)[\\/]/.test(file.slice(dir.length)))
    .sort()
    .map((file) => clean(readFileSync(file, "utf8")));
  // A file that only names another one, such as a link that was not followed, is no licence.
  return texts.some((text) => text.length > 400) ? texts : [];
}

/** The texts of a package: its own, else those of a package of the same repository, and the ones
 * kept in `extra` for what the package leaves out. */
export function textsOf(wanted: Package, all: readonly Package[], extra: string): string[] {
  let texts = textsIn(wanted.dir);
  if (texts.length === 0 && wanted.repository !== null) {
    const same = all.filter((p) => p.repository === wanted.repository && p.licence === wanted.licence);
    texts = same.map((p) => textsIn(p.dir)).find((found) => found.length > 0) ?? [];
  }
  const kept = join(extra, `${wanted.name}.txt`);
  return existsSync(kept) ? [...texts, clean(readFileSync(kept, "utf8"))] : texts;
}

/** The page of the Rust toolchain about its standard library, as text; `text` gets each licence. */
export function standardLibrary(page: string, text: (licence: string) => string): string {
  const entities: Record<string, string> = { "#34": '"', "#39": "'", "#60": "<", "#62": ">", amp: "&" };
  const plain = (html: string) =>
    html
      .replace(/<[^>]*>/g, "")
      .replace(/&(#34|#39|#60|#62|amp);/g, (_, name: string) => entities[name] ?? "");
  const body = page.slice(page.indexOf('<h2 id="short-version">'));
  return plain(body.replace(/<pre>(.*?)<\/pre>/gs, (_, licence: string) => text(clean(plain(licence)))))
    .replace(/^[ \t]+|[ \t]+$/gm, "")
    .replace(/\n{2,}/g, "\n")
    .trim();
}

function run(program: string, ...args: string[]): string {
  return execFileSync(program, args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 28 });
}

function crates(): { shipped: Package[]; all: Package[] } {
  const all = new Map<string, Package>();
  const shipped = new Set<string>();
  for (const manifest of manifests) {
    const from = ["--locked", "--manifest-path", manifest];
    const { packages } = JSON.parse(run("cargo", "metadata", "--format-version", "1", ...from)) as {
      packages: {
        name: string;
        version: string;
        license: string | null;
        repository: string | null;
        source: string | null;
        manifest_path: string;
      }[];
    };
    for (const p of packages) {
      if (p.source === null) continue; // Spillway's own
      all.set(`${p.name} v${p.version}`, {
        name: p.name,
        version: p.version,
        licence: p.license ?? "see the text",
        repository: p.repository,
        url: `https://crates.io/crates/${p.name}/${p.version}`,
        dir: join(p.manifest_path, ".."),
      });
    }
    // Procedural macros and build scripts run during the build: they are not in the programs.
    const tree = ["tree", "--workspace", "-e", "normal,no-proc-macro", "--prefix", "none", "-f", "{p}"];
    for (const target of targets) {
      for (const line of run("cargo", ...tree, "--target", target, ...from).split("\n")) {
        shipped.add(line.split(" ").slice(0, 2).join(" "));
      }
    }
  }
  return {
    shipped: [...all].filter(([id]) => shipped.has(id)).map(([, p]) => p),
    all: [...all.values()],
  };
}

function npmPackages(): Package[] {
  const view = join(root, "crates/spillway/ui");
  const { packages } = JSON.parse(readFileSync(join(view, "package-lock.json"), "utf8")) as {
    packages: Record<string, { version: string; license?: string; dev?: true }>;
  };
  return Object.entries(packages)
    .filter(([path, p]) => path !== "" && p.dev === undefined)
    .map(([path, p]) => {
      const name = path.slice(path.lastIndexOf("node_modules/") + "node_modules/".length);
      return {
        name,
        version: p.version,
        licence: p.license ?? "none declared",
        repository: null,
        url: `https://www.npmjs.com/package/${name}/v/${p.version}`,
        dir: join(view, path),
      };
    });
}

function main(output: string): string[] {
  const problems: string[] = [];
  const numbers = new Map<string, number>();
  const number = (text: string) => {
    if (!numbers.has(text)) numbers.set(text, numbers.size + 1);
    return numbers.get(text);
  };
  const extra = join(import.meta.dirname, "licences");
  const list = (packages: Package[], all: Package[]) =>
    packages
      .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : a.version < b.version ? -1 : 1))
      .map((p) => {
        const texts = textsOf(p, all, extra);
        if (texts.length === 0) problems.push(`${p.name} ${p.version} (${p.licence}) has no licence text`);
        const found = [...new Set(texts.map(number))].join(", ");
        return `${p.name} ${p.version}\n    ${p.licence}; text ${found}\n    ${p.url}`;
      })
      .join("\n");

  const { shipped, all } = crates();
  const npm = npmPackages();
  for (const p of npm) {
    if (!allowed(p.licence, npmLicences)) problems.push(`${p.name} ${p.version}: ${p.licence} is not allowed`);
  }
  const page = join(run("rustc", "--print", "sysroot").trim(), "share/doc/rust/COPYRIGHT-library.html");
  const sections = [
    "THIRD-PARTY SOFTWARE IN SPILLWAY\n\nSpillway itself is under the Apache License 2.0. Its programs hold the software below, under the\n" +
      "licences named there. Each one refers to its texts, by number, at the end of this file. The source\n" +
      "of each package, used unmodified, is at its address.",
    `RUST PACKAGES\n\n${list(shipped, all)}`,
    `PACKAGES AND FONTS OF THE DESKTOP APPLICATION'S VIEW\n\n${list(npm, npm)}`,
    `RUST STANDARD LIBRARY\n\n${standardLibrary(readFileSync(page, "utf8"), (text) => `Text ${number(text)}`)}`,
  ];
  const line = "=".repeat(80);
  for (const [text, n] of numbers) sections.push(`TEXT ${n}\n\n${text}`);
  if (problems.length === 0) {
    writeFileSync(output, `${sections.join(`\n\n${line}\n`)}\n`);
    console.log(`${basename(output)}: ${shipped.length} crates, ${npm.length} npm packages, ${numbers.size} texts`);
  }
  return problems;
}

if (import.meta.main) {
  const output = process.argv[2];
  if (output === undefined) throw new Error("usage: node scripts/release/licences.ts <output>");
  const problems = main(output);
  for (const problem of problems) console.error(`licences: ${problem}`);
  if (problems.length > 0) {
    console.error("licences: for a missing text, add scripts/release/licences/<package>.txt (docs/en/releases.md)");
    process.exitCode = 1;
  }
}
