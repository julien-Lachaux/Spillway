import { shallowRef } from "vue";

import type { DataClient } from "./data/client";
import type { ModelMatrix } from "./data/types";

/** The highest level of the matrix, the one that needs the operator's validation. */
export function topOf(matrix: ModelMatrix): number {
  return Math.max(...matrix.levels.map((level) => level.number));
}

/** The models that work as agents at one level, in the order of the pick; `excluded`: this private project never gets it. */
export function modelsOf(matrix: ModelMatrix, level: number, project: string) {
  const open = matrix.public_projects.includes(project);
  return matrix.models
    .filter((model) => model.level === level && model.lane === "agent")
    .map((model) => ({ ...model, excluded: !open && !model.private_code }));
}

/** What puts every task of the project or of the role at the highest level, whatever its level. */
export function topByDefault(matrix: ModelMatrix, project: string, agent: string): "project" | "role" | null {
  if (matrix.level_5_projects.includes(project)) return "project";
  return matrix.level_5_agents.includes(agent) ? "role" : null;
}

/** `undefined` while it is read, `null` when there is none that can be used. */
export function useMatrix(client: DataClient) {
  const matrix = shallowRef<ModelMatrix | null>();
  client.modelMatrix().then(
    (read) => (matrix.value = read.levels.length && !read.problem ? read : null),
    () => (matrix.value = null),
  );
  return matrix;
}
