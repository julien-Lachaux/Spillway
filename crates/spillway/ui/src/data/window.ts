/** The window of the application, which has no frame of the system: what its buttons ask of it. */
export interface AppWindow {
  minimize(): Promise<void>;
  toggleMaximize(): Promise<void>;
  close(): Promise<void>;
  isMaximized(): Promise<boolean>;
}

/**
 * In a browser there is no window to drive: it only remembers what was asked, on the page, where a
 * test reads it.
 */
export function fakeWindow(): AppWindow {
  let maximized = false;
  const asked = (what: string) => {
    document.documentElement.dataset.window = what;
  };
  return {
    minimize: async () => asked("minimize"),
    close: async () => asked("close"),
    toggleMaximize: async () => {
      maximized = !maximized;
      asked(maximized ? "maximize" : "restore");
      window.dispatchEvent(new Event("resize"));
    },
    isMaximized: async () => maximized,
  };
}
