// What the form of a provider starts from, for the tools we know. Only here: the programs of
// Spillway name no tool, and what the operator saves is theirs. To know another tool, add it here.
export interface Starter {
  id: string;
  /** The tool, and what it reaches. */
  label: string;
  /** As in `routing.toml`. */
  provider: string;
  /** Where the tool installs itself, the first found wins. `~/`: the account of the agents. */
  programs: string[];
  /** After the program. */
  command: string[];
  test: string[];
  /** After the program, where nothing but the project is within reach. */
  isolated: string[];
  /** The variable of its key. */
  key: string;
  /** Where the key comes from. */
  keyFrom: string;
  domains: string[];
  /** The name the tool gives a model of the matrix; `null`: it cannot be guessed. */
  model: (id: string) => string | null;
  /** Where to read the names, when they cannot be guessed. */
  names?: string;
}

/** `provider/model@date` without its date. */
const undated = (id: string) => id.replace(/@.*$/, "");

const opencode = {
  programs: ["opencode", "~/.opencode/bin/opencode"],
  command: ["run", "--auto", "--model", "{model}"],
  isolated: ["run", "--auto", "--model", "{model}"],
};

export const starters: Starter[] = [
  {
    id: "claude-code",
    label: "Claude Code",
    provider: "anthropic",
    programs: ["claude", "~/.local/bin/claude"],
    // Files of the workspace only, and Git's `add` and `commit`: Claude Code already allows the
    // commands that only read (`git diff`, `git log`), and refuses what it cannot ask about.
    command: [
      ...["-p", "--model", "{model}", "--restricted", "--strict-mcp-config"],
      ...["--tools", "Read,Glob,Grep,Edit,Write,Bash"],
      ...["--allowedTools", "Bash(git add *),Bash(git commit *)"],
      ...["--permission-mode", "acceptEdits"],
    ],
    test: ["auth", "status"],
    // The sandbox or the container is the limit there.
    isolated: ["-p", "--model", "{model}", "--dangerously-skip-permissions"],
    key: "CLAUDE_CODE_OAUTH_TOKEN",
    keyFrom: "Jeton de l'abonnement : claude setup-token, dans un terminal.",
    domains: ["api.anthropic.com"],
    model: (id) => undated(id).replace(/^[^/]*\//, ""),
  },
  {
    ...opencode,
    id: "opencode-nvidia",
    label: "OpenCode avec NVIDIA",
    provider: "nvidia",
    test: ["models", "nvidia"],
    key: "NVIDIA_API_KEY",
    keyFrom: "Clé créée sur build.nvidia.com.",
    domains: ["integrate.api.nvidia.com"],
    // Its names hold the maker of the model (nvidia/<maker>/<model>), the matrix does not.
    model: () => null,
    names: "opencode models nvidia",
  },
  {
    ...opencode,
    id: "opencode-google",
    label: "OpenCode avec Gemini",
    provider: "google",
    test: ["models", "google"],
    key: "GOOGLE_GENERATIVE_AI_API_KEY",
    keyFrom: "Clé créée dans Google AI Studio.",
    domains: ["generativelanguage.googleapis.com"],
    model: undated,
  },
];

/** What lets the agent of these tools run any command without asking, among the words of a command. */
const unattended = ["--auto", "--dangerously-skip-permissions", "bypassPermissions"];
export const freedoms = (command: string[]) =>
  command.filter(
    (word, i) =>
      unattended.includes(word) ||
      // `Bash` alone, not `Bash(git add *)`; `--tools` only says what exists.
      (/(^|[\s,=])Bash(\(\*?\))?($|[\s,])/.test(word) && !/^--tools(=|$)/.test(word) && command[i - 1] !== "--tools"),
  );

/** What an environment is asked to look for. */
export const programs = [...new Set(starters.flatMap((s) => s.programs))];

/** Where the tool is, among what an environment found. */
export function installed(starter: Starter, found: { name: string; path: string }[]): string | undefined {
  return starter.programs.map((name) => found.find((f) => f.name === name)?.path).find(Boolean);
}
