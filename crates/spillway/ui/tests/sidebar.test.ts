import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useFolded } from "../src/sidebar";

const KEY = "spillway.sidebar.folded";

beforeEach(() => localStorage.clear());
afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

describe("the folded sidebar", () => {
  it("is unfolded the first time", () => {
    expect(useFolded().value).toBe(false);
  });

  it("is found again as it was left, folded or not", () => {
    useFolded().value = true;
    const next = useFolded();
    expect(next.value).toBe(true);
    next.value = false;
    expect(useFolded().value).toBe(false);
  });

  it("is unfolded when what was kept is not a choice", () => {
    localStorage.setItem(KEY, "<b>yes</b>");
    expect(useFolded().value).toBe(false);
  });

  it("still folds when nothing can be read or kept", () => {
    const refused = () => {
      throw new DOMException("refused", "SecurityError");
    };
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(refused);
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(refused);
    const folded = useFolded();
    expect(folded.value).toBe(false);
    folded.value = true;
    expect(folded.value).toBe(true);
  });
});
