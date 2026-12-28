import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { createApp } from "vue";

import App from "./App.vue";
import { fakeClient } from "./data/client";
import { tauriClient } from "./data/tauri";
// The fonts of the theme, served by the application itself. The latin subset covers French.
import "@fontsource/ibm-plex-mono/latin-400.css";
import "@fontsource/ibm-plex-mono/latin-500.css";
import "@fontsource/ibm-plex-sans/latin-400.css";
import "@fontsource/ibm-plex-sans/latin-500.css";
import "@fontsource/ibm-plex-sans/latin-600.css";
import "@fontsource/rubik/latin-600.css";
import "./tokens.css";
import "./theme.css";

// In the application, the Rust core; in a browser, the fake data.
createApp(App, isTauri() ? { client: tauriClient(invoke), frame: getCurrentWindow() } : { client: fakeClient() }).mount("#app");
