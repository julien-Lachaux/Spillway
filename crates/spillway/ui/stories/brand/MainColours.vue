<script setup lang="ts">
import { group, tokens, type Language } from "./Specimens";
import { mainColours, type Colour, type FlatToken } from "../../design-system/tokens";
import type { Accent } from "../../src/display";
import { displayText } from "../../src/strings";

const props = defineProps<{ language: Language }>();

const french = props.language === "fr";
const hex = (token: FlatToken) => (token.value as Colour).hex;
const short = (token: FlatToken) => token.path.split(".").at(-1)!;
const light = ["brand", "accent", "brand-hot"];
const states = ["ok", "warn", "crit", "info"];
const colours = mainColours(tokens).map((name) => {
  const own = name === "pink" ? group("color") : group(`main.${name}`);
  return {
    name,
    label: french ? displayText.colours[name as Accent] : name[0]!.toUpperCase() + name.slice(1),
    light: light.map((one) => own.find((token) => short(token) === one)!),
    shifted: name === "pink" ? [] : own.filter((token) => states.includes(short(token))),
  };
});
</script>

<template>
  <div class="scroll" role="region" tabindex="0" :aria-label="french ? 'Couleurs principales' : 'Main colours'">
    <table>
      <thead>
        <tr>
          <th scope="col">{{ french ? "Couleur" : "Colour" }}</th>
          <th v-for="one in light" :key="one" scope="col"><code>{{ one }}</code></th>
          <th scope="col">{{ french ? "États décalés" : "Shifted states" }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="colour in colours" :key="colour.name">
          <th scope="row">{{ colour.label }}</th>
          <td v-for="token in colour.light" :key="token.path" class="mono"><span class="name"><span class="swatch" :style="{ background: hex(token) }"></span>{{ hex(token) }}</span></td>
          <td class="mono">
            <span v-for="token in colour.shifted" :key="token.path" class="name"><span class="swatch" :style="{ background: hex(token) }"></span>{{ short(token) }} {{ hex(token) }}</span>
            <template v-if="colour.shifted.length === 0">{{ french ? "aucun" : "none" }}</template>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>

<style scoped>
.name {
  display: flex;
  align-items: center;
  gap: 10px;
}

.name + .name {
  margin-top: 6px;
}

.swatch {
  flex: none;
  width: 28px;
  height: 20px;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
}
</style>
