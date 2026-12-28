import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { createApp } from "vue";

import App from "./App.vue";
import { fakeClient } from "./data/client";
import { tauriClient } from "./data/tauri";
import { fakeWindow } from "./data/window";
import { DEFAULT, draw, keptZoom } from "./display";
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
const props = isTauri()
  ? { client: tauriClient(invoke), frame: getCurrentWebviewWindow() }
  : { client: fakeClient(), frame: fakeWindow() };
// At its zoom before anything is shown: the page would otherwise change size under the eyes.
const zoom = keptZoom();
const ready = zoom === DEFAULT ? Promise.resolve() : draw(props.frame, zoom);
void ready.then(() => createApp(App, props).mount("#app"));
