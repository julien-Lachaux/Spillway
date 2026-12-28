import type { Meta } from "@storybook/vue3-vite";

import { parameters, screen } from "./screen";

const meta: Meta = { id: "screens-new-project", title: "Écrans/Projet guidé", tags: ["!autodocs"], parameters };
export default meta;

const named = (name: string) => [{ field: "Nom du projet", value: name }, "Continuer", "Continuer"];
const described = [...named("demo-new"), "Décrire le projet"];
const idea = { field: "Texte de départ", value: "Une application de notes, partagée par une équipe." };
const answer = JSON.stringify({
  schema_version: 1,
  project: { name: "demo-new", surfaces: ["ui", "service"] },
  languages: "to-be-decided",
  workspace: { up: "to-be-decided" },
  tests: { unit: { command: ["pnpm", "test"] } },
  open_questions: [{ question: "Les notes doivent-elles rester lisibles hors connexion ?" }],
});
const prompt = [...described, idea, "Continuer"];
const answered = [...prompt, "Copier le prompt et votre texte", "J'ai la réponse du modèle"];
const start = "#/new-project";

export const Checks = screen("1. Vérifications", start, { then: named("demo-new") });
export const NoKey = screen("1. Clé SSH du poste manquante", start, {
  then: [...named("demo-no-key"), "Créer une clé SSH"],
});
export const NoIdentity = screen("1. Identité Git manquante", start, { then: named("demo-no-identity") });
export const Idea = screen("2. Texte de départ", start, { then: [...described, idea] });
export const Prompt = screen("2. Prompt à copier", start, { then: prompt });
export const Refused = screen("2. Réponse refusée", start, {
  then: [
    ...answered,
    { field: "Réponse du modèle", value: answer.replace('"to-be-decided"', "3") },
    "Vérifier la réponse",
  ],
});
export const Points = screen("2. Points à décider", start, {
  then: [...answered, { field: "Réponse du modèle", value: answer }, "Vérifier la réponse", "Continuer", "Continuer"],
});
export const DeployKey = screen("3. Clé de déploiement", start, {
  then: [...described, "Passer, je le ferai plus tard"],
});
export const NoWorkspace = screen("4. Atelier à décider", start, {
  then: [
    ...named("demo-undecided"),
    "Décrire le projet",
    "Passer, je le ferai plus tard",
    "Copier la clé et ouvrir GitHub",
    "Continuer",
  ],
});
export const Deployed = screen("4. Premier atelier prêt", start, {
  then: [...described, "Passer, je le ferai plus tard", "Copier la clé et ouvrir GitHub", "Continuer"],
  at: /^Déploiement de/,
});
