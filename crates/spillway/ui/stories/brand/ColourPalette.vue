<script setup lang="ts">
import { ratio } from "../../design-system/contrast";
import type { Colour } from "../../design-system/tokens";
import { group, nameOf, purpose, tokens, type Language } from "./Specimens";

const props = defineProps<{ language: Language }>();

const french = props.language === "fr";
const ground = (tokens.find(({ path }) => path === "color.bg")!.value as Colour).hex;
const colours = group("color").map((token) => {
  const { hex, alpha } = token.value as Colour;
  return {
    token,
    hex: alpha === undefined ? hex : `${hex} · ${Math.round(alpha * 100)}${french ? " %" : "%"}`,
    contrast: alpha === undefined ? ratio(hex, ground).toFixed(1).replace(".", french ? "," : ".") : undefined,
  };
});
</script>

<template>
  <div class="scroll" role="region" tabindex="0" :aria-label="language === 'fr' ? 'Couleurs' : 'Colours'">
    <table>
      <thead>
        <tr v-if="language === 'fr'"><th scope="col">Couleur</th><th scope="col">Valeur</th><th scope="col">Sur bg</th><th scope="col">Rôle</th></tr>
        <tr v-else><th scope="col">Colour</th><th scope="col">Value</th><th scope="col">On bg</th><th scope="col">Role</th></tr>
      </thead>
      <tbody>
        <tr v-for="{ token, hex, contrast } in colours" :key="token.path">
          <th scope="row"><span class="name"><span class="swatch" :style="{ background: `var(${token.extension.css})` }"></span><code>{{ nameOf(token) }}</code></span></th>
          <td class="mono">{{ hex }}<span class="detail">{{ token.extension.css }}</span></td>
          <td class="mono">{{ contrast ? `${contrast}:1` : "" }}</td>
          <td>{{ purpose(token, language) }}</td>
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

.swatch {
  flex: none;
  width: 40px;
  height: 28px;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
}
</style>
