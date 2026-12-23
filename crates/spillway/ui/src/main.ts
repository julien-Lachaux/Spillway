import { createApp } from "vue";

import App from "./App.vue";
import { fakeClient } from "./data/client";
import "./theme.css";

createApp(App, { client: fakeClient() }).mount("#app");
