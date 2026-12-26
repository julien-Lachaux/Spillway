import { shallowRef } from "vue";

import type { DataClient } from "./data/client";
import type { Matrix } from "./data/types";

/** The models of one level in the order of the pick; `excluded`: this private project never gets it. */
export function modelsOf(matrix: Matrix, level: number, project: string) {
  const open = matrix.public_projects.includes(project);
  return matrix.models
    .filter((model) => model.level === level)
    .map((model) => ({ ...model, excluded: !open && !model.private_code }));
}

/** What puts every task of the project or of the role at the highest level, whatever its level. */
export function topByDefault(matrix: Matrix, project: string, agent: string): "project" | "role" | null {
  if (matrix.level_5_projects.includes(project)) return "project";
  return matrix.level_5_agents.includes(agent) ? "role" : null;
}

/** `undefined` while it is read, `null` when there is none that can be used. */
export function useMatrix(client: DataClient) {
  const matrix = shallowRef<Matrix | null>();
  client.matrix().then(
    (read) => (matrix.value = read),
    () => (matrix.value = null),
  );
  return matrix;
}
