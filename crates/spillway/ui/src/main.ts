import { invoke, isTauri } from "@tauri-apps/api/core";
import { createApp } from "vue";

import App from "./App.vue";
import { fakeClient } from "./data/client";
import { tauriClient } from "./data/tauri";
import "./theme.css";

// In the application, the Rust core; in a browser, the fake data.
createApp(App, { client: isTauri() ? tauriClient(invoke) : fakeClient() }).mount("#app");
