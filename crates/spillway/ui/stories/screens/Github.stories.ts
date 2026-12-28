import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-github", title: "Écrans/Compte GitHub", tags: ["!autodocs"], parameters };
export default meta;

const unlinked = { data: { github: null } };

export const Link = screen("Lier un compte", "#/link-github", unlinked);
export const Code = screen("Code à saisir", "#/link-github", {
  ...unlinked,
  then: ["Reprendre la configuration"],
});
export const NoKeychain = screen("Trousseau absent", "#/link-github", {
  data: { github: null, keychain: "missing" },
  then: ["Reprendre la configuration", "Copier le code et ouvrir GitHub"],
});
export const Repositories = screen("Choix des dépôts", "#/link-github", {
  ...unlinked,
  then: ["Reprendre la configuration", "Copier le code et ouvrir GitHub", "Continuer"],
});
