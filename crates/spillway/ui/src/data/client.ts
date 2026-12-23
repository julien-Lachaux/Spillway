import fake from "./fake.json";
import type { EnvironmentSnapshot } from "./types";

/**
 * Where the view gets its data. The view never reaches SSH or the database: in the
 * application, an implementation will call the Rust core.
 */
export interface DataClient {
  listEnvironments(): Promise<EnvironmentSnapshot[]>;
}

/** Fake data. A Rust test checks that it still matches the contract types. */
export function fakeClient(
  environments: EnvironmentSnapshot[] = fake.environments as EnvironmentSnapshot[],
): DataClient {
  return { listEnvironments: () => Promise.resolve(structuredClone(environments)) };
}
