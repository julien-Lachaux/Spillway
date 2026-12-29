/** The window of the application, which has no frame of the system: what its buttons ask of it. */
export interface AppWindow {
  minimize(): Promise<void>;
  toggleMaximize(): Promise<void>;
  close(): Promise<void>;
  isMaximized(): Promise<boolean>;
  /** Draws the whole view larger or smaller, as a browser does; 1 is its own size. */
  setZoom(factor: number): Promise<void>;
  /** The operator quits while agents work here: the titles of their tasks. Answers with what stops listening. */
  listen(event: "quitting", heard: (event: { payload: string[] }) => void): Promise<() => void>;
}

/**
 * In a browser there is no window to drive: it only remembers what was asked, on the page, where a
 * test reads it. `working`: the tasks whose agent works here, for which it does not close.
 */
export function fakeWindow(working: string[] = []): AppWindow {
  let maximized = false;
  const listeners = new Set<(event: { payload: string[] }) => void>();
  const asked = (what: string) => {
    document.documentElement.dataset.window = what;
  };
  return {
    minimize: async () => asked("minimize"),
    close: async () => {
      if (working.length) listeners.forEach((heard) => heard({ payload: working }));
      else asked("close");
    },
    listen: async (_, heard) => {
      listeners.add(heard);
      return () => listeners.delete(heard);
    },
    toggleMaximize: async () => {
      maximized = !maximized;
      asked(maximized ? "maximize" : "restore");
      window.dispatchEvent(new Event("resize"));
    },
    isMaximized: async () => maximized,
    setZoom: async (factor) => {
      document.documentElement.dataset.zoom = String(factor);
    },
  };
}
