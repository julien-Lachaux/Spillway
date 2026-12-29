// Every text of the interface, in French (the language decided for the interface).
import type {
  Assigned,
  BriefPoint,
  BriefReading,
  Check,
  EnvironmentInfo,
  EnvironmentStatus,
  JobReason,
  KeyState,
  Passed,
  Preflight,
  PublicationStep,
  Day,
  Role,
  RulePass,
  RulesetState,
  RulesetValue,
  RuleTrigger,
  RunState,
  Task,
  TaskState,
  Activity,
  Wanted,
  WorkspaceState,
} from "./data/types";
import type { Accent } from "./display";
import type { InstallProblem } from "./github-setup";
import type { ShownState } from "./rulesets";

/** In French, zero is singular. */
const plural = (count: number, one: string, more: string) => `${count} ${Math.abs(count) < 2 ? one : more}`;

export const runState: Record<RunState, string> = {
  waiting: "En attente",
  running: "En cours",
  done: "Réussi",
  failed: "Échec",
  cancelled: "Annulé",
  timeout: "Délai dépassé",
  disconnected: "Connexion perdue",
};

export const checkName: Record<Check["id"], string> = {
  settings: "Réglages",
  engine: "Moteur de conteneurs",
  proxy: "Proxy",
  identity: "Identité Git",
  runner: "Runner",
  queue: "File de runs",
  isolation: "Isolation des agents",
  metrics: "Relevés",
  approvals: "Approbations",
};

export const keyState: Record<KeyState, string> = {
  active: "Active",
  revoked: "Révoquée sur GitHub",
  unknown: "Inconnue : GitHub injoignable depuis l'environnement",
};

export const autoUpdate: Record<NonNullable<EnvironmentInfo["auto_update"]>, string> = {
  off: "Désactivée",
  patch: "Correctifs",
  minor: "Correctifs et versions mineures",
};

export const updateState: Record<NonNullable<EnvironmentInfo["update"]>["state"], string> = {
  pending: "demandée",
  waiting: "attend qu'aucun agent ne tourne",
  done: "faite",
  refused: "refusée",
  failed: "en échec",
};

export const role: Record<Role, string> = {
  sensei: "Sensei",
  dev: "Dev",
  runner: "Runner",
  orchestrator: "Orchestrateur",
};

export const environmentStatus: Record<EnvironmentStatus, string> = {
  ok: "Joignable",
  stale: "Injoignable",
  absent: "Non installé",
  incompatible: "Incompatible",
  error: "Erreur",
  unconfirmed: "Non confirmé",
};

export const workspaceState: Record<WorkspaceState, string> = {
  starting: "Démarrage",
  running: "En marche",
  stopped: "Arrêté",
  failed: "Échec",
  removing: "Suppression",
};

export const taskState: Record<TaskState, string> = {
  waiting: "En attente",
  running: "En cours",
  review: "En revue",
  done: "Terminée",
  failed: "En échec",
};

export const waitingReason: Record<NonNullable<Task["waiting_reason"]>, string> = {
  approval: "validation de l'opérateur",
  no_environment: "aucun environnement",
  limit: "limite atteinte",
  no_model: "aucun modèle",
  runner: "de quoi lancer les tests",
  operator: "une décision de l'opérateur",
  environment_unreachable: "environnement injoignable",
  reviewer: "le relecteur",
  publication: "la publication",
};

export const testResult = (value: string | null): string =>
  value === null ? "—" : ({ passed: "Réussis", green: "Réussis", failed: "En échec", red: "En échec" }[value] ?? value);

/** The steps the orchestrator writes in the progress of a task. */
export const taskStep: Record<string, string> = {
  prepare: "Préparation",
  work: "Travail de l'agent",
  tests: "Tests",
  review: "Revue",
  publish: "Publication",
};

export const reviewState = (value: string): string =>
  ({ pending: "En attente", accepted: "Acceptée", changes: "Changements demandés", rejected: "Refusée" })[
    value
  ] ?? value;

export const taskType: Record<string, string> = {
  planning: "Planification",
  code: "Écriture de code",
  tests: "Tests",
  refactor: "Refactoring",
  docs: "Documentation",
  "commit-message": "Message de commit",
  debug: "Débogage",
  deploy: "Déploiement",
  "env-setup": "Mise en place d'environnement",
  misc: "Divers",
};

/** The levels 1 to 5 of the model matrix. */
export const levelName = ["1 · trivial", "2 · standard", "3 · complexe", "4 · difficile", "5 · critique"];

export const activityType: Record<Activity["type"], string> = {
  "task.done": "Tâche terminée",
  "task.failed": "Tâche en échec",
  "task.review_waiting": "Revue en attente",
  "environment.unreachable": "Environnement injoignable",
};

export const text = {
  sections: { overview: "Aperçu", environments: "Environnements", groups: "Groupes", projects: "Projets", workspaces: "Ateliers", runners: "Runners", orchestrator: "Orchestrateur", tasks: "Tâches", activity: "Activité", notifications: "Notifications", journal: "Journal", rules: "Règles", configuration: "Configuration", docs: "Documentation" },
  sectionsLabel: "Sections",
  skip: "Aller au contenu",
  loading: "Chargement…",
  loadFailed: "Impossible de lire les environnements.",
  retry: "Réessayer",
  refresh: "Actualiser",
  refreshing: "Lecture en cours…",
  refreshed: "Données relues.",
  refreshMissed: "La relecture a échoué : les données affichées sont les précédentes.",
  readAt: "Dernière lecture :",
  readMissed: "Relecture impossible. Dernière lecture :",
  local: "ce poste",
  unknownWorkspaces: "Ateliers inconnus : aucune donnée reçue.",
  lastKnown: "Dernières données connues, reçues le",
  version: "Version",
  workspaces: (count: number) => `${count} atelier${count > 1 ? "s" : ""}`,
  caption: (environment: string) => `Ateliers de ${environment}`,
  columns: { workspace: "Projet · branche", state: "État", url: "URL", worktree: "Worktree", created: "Créé" },
  byOperator: "Opérateur",
  byAgent: (name: string) => `Agent · ${name}`,
  environmentColumn: "Environnement",
  stale: "Périmé",
  readOn: (when: string) => `Périmé : lu le ${when}`,
  copy: "Copier",
  copyUrl: (url: string) => `Copier ${url}`,
  copied: (url: string) => `Copié : ${url}`,
  copyFailed: "La copie a échoué : sélectionnez l'adresse.",
  clean: "Propre",
  dirtyFiles: (count: number) => `${count} fichier${count > 1 ? "s" : ""} non commité${count > 1 ? "s" : ""}`,
  dirtyUnknown: "État inconnu : compté comme modifié",
  ahead: (count: number) => `${count} commit${count > 1 ? "s" : ""} non poussé${count > 1 ? "s" : ""}`,
  noUpstream: "Sans branche distante",
  projectColumns: ["Projet", "Groupe", "Dépôt GitHub", "Cloné sur", "Version minimale", "Ateliers", "Règles"],
  noClone: "Aucun clone connu",
  noGroup: "Aucun",
  noPin: "Non définie",
  noUpCommand: "Sans commande de démarrage",
  workspacesNotRead: (names: string) => `Ateliers inconnus, aucune donnée reçue : ${names}.`,
  repositoriesNotRead: (names: string) => `Répertoires inconnus, aucune donnée reçue : ${names}.`,
  unknownProject: "Ce projet n'est pas connu.",
  allProjectsBack: "Tous les projets",
  group: "Groupe",
  repository: "Dépôt",
  defaultBranch: "Branche par défaut",
  pinned: "Version épinglée",
  clones: "Environnements et clés de déploiement",
  cloneColumns: ["Environnement", "Empreinte de la clé", "Dernière synchronisation"],
  clonesCaption: "Clones du projet",
  runnerColumns: ["Runner", "État", "En cours", "En attente", "Environnements dev rattachés", "Dernier résultat"],
  queueOf: (name: string) => `File de ${name}`,
  noResult: "Aucun",
  unknownWorkspace: "Cet atelier n'est pas connu.",
  allWorkspaces: "Tous les ateliers",
  information: "Informations",
  containersTitle: "Conteneurs",
  containerColumns: ["Conteneur", "État", "CPU", "Mémoire", "Processus", "Limites"],
  noContainer: "Aucun conteneur.",
  containersUnknown: "Conteneurs inconnus : l'environnement ne répond pas.",
  containerLimits: (cpus: number, memory: string, pids: number, origin: "project" | "environment") =>
    `${cpus} CPU, ${memory}, ${pids} processus (${origin === "project" ? "projet" : "environnement"})`,
  megabytes: (value: number) => `${Math.round(value / 1024 / 1024)} Mo`,
  logs: "Journaux",
  logsLabel: "Journaux de l'atelier",
  noLog: "Aucune ligne de journal.",
  logsUnknown: "Journaux inconnus : l'environnement ne répond pas.",
  worktree: "Worktree",
  url: "URL",
  state: "État",
  branch: "Branche",
  project: "Projet",
  created: "Créé",
  filterEnvironment: "Environnement",
  filterProject: "Projet",
  allEnvironments: "Tous les environnements",
  allProjects: "Tous les projets",
  leftovers: "Restes sans application",
  leftoverColumns: ["Quoi", "Projet · branche ou adresse", "État"],
  leftoverWorktree: "Worktree",
  leftoverRoute: "URL",
  leftoverOrphan: "Sans atelier",
  leftoversTable: "Tableau des restes",
  leftoversUnchecked: (names: string) => `Non vérifiés, ils ne répondent pas : ${names}.`,
  leftoversNotRead: "Restes sans application non vérifiés : l'environnement ne répond pas.",
  noUrl: "Pas d'URL",
  containers: (running: number, total: number) => `${running}/${total} conteneurs`,
  indicators: "Indicateurs",
  attention: "À traiter",
  nothingToDo: "Rien à traiter.",
  critical: (count: number) => (count === 0 ? "aucune critique" : `${count} critique${count > 1 ? "s" : ""}`),
  tones: { failure: "Critique", grant: "Attention", review: "Relecture", command: "Commandes à approuver" },
  workspacesTile: "Ateliers · agents en parallèle",
  devEnvironments: (count: number) => `${count} environnement${count > 1 ? "s" : ""} dev`,
  runs: "Runs",
  runsDetail: (running: number, waiting: number) => `${running} en cours · ${waiting} en attente`,
  runsUnknown: "Inconnus",
  runsMissing: (count: number) => `${count} runner${count > 1 ? "s" : ""} sans réponse`,
  loadingValue: "…",
  workspacesLabel: "Ateliers",
  workspacesGauge: (used: number, limit: number) => `${used} ateliers sur ${limit}`,
  runsGauge: (used: number, limit: number) => `${used} runs en cours sur ${limit}`,
  limitReached: "Limite atteinte",
  measure: { cpu: "CPU", memory: "Mémoire" },
  above: (limit: number) => `seuil ${limit} %`,
  saturated: "saturé",
  noMeasure: "Mesures indisponibles.",
  lastContact: "Dernier contact",
  curve: (measure: string, environment: string, low: number, high: number, now: number) =>
    `${measure} de ${environment} sur les 30 dernières minutes : de ${low} à ${high} %, actuellement ${now} %`,
  accessLocal: "Local (ce poste)",
  accessSsh: "SSH",
  compatible: "Compatible",
  incompatibleContract: "Incompatible (contrat)",
  compatibilityUnknown: "Inconnue",
  runsAtOnce: (count: number) => `${count} run${count > 1 ? "s" : ""}`,
  unknown: "Inconnu",
  none_: "Aucun",
  unknownEnvironment: "Cet environnement n'est pas connu.",
  backToList: "Tous les environnements",
  tabs: { workspaces: "Ateliers", repositories: "Répertoires", queue: "File" },
  tabsLabel: (name: string) => `Contenu de ${name}`,
  cards: {
    resources: "Ressources",
    load: "Charge",
    roles: "Rôles",
    runs: "Runs",
    version: "spillway-env",
    checks: "Vérifications",
    connection: "Connexion",
  },
  sendsTo: "Runs envoyés à",
  runsHere: "cet environnement (aucun runner)",
  mayReceive: "Peuvent envoyer ici",
  nobody: "Aucun environnement rattaché.",
  autoUpdate: "Mise à jour auto.",
  update: "Mise à jour",
  noChecks: "Jamais vérifié.",
  noLoad: "Charge inconnue.",
  noRole: "Rôles inconnus.",
  checkOk: "correct",
  checkFailed: "à corriger",
  address: "Adresse",
  system: "Système",
  engine: "Moteur",
  domain: "Domaine des URL",
  scheme: "Schéma",
  repositoryColumns: ["Projet", "Dépôt", "Empreinte de la clé", "Dernière synchronisation"],
  repositoriesCaption: (name: string) => `Répertoires de ${name}`,
  unknownRepositories: "Répertoires inconnus : aucune donnée reçue.",
  never: "Jamais",
  queueColumns: ["Run", "Projet", "Tâche", "Origine", "État", "Début", "Fin"],
  queueCaption: (name: string) => `Runs de ${name}`,
  queueUnknown: "File inconnue : le runner ne répond pas.",
  exitCode: (code: number) => `code ${code}`,
  cancel: "Annuler",
  pending: (label: string) => `En cours : ${label}…`,
  holding: "Maintenez pour supprimer…",
  held: "Appui validé : confirmez la suppression.",
  holdCancelled: "Suppression annulée : relâché trop tôt.",
  holdHint: "Maintenez le bouton appuyé pour supprimer.",
  failedUnknown: "L'action a échoué, pour une raison que cette application ne connaît pas.",
  technicalDetail: "Détail technique :",
  workspaceError: "L'atelier signale une erreur.",
  actionFailed: (code: string) => `L'action a échoué : ${code}`,
  removeWorkspace: "Supprimer l'atelier",
  removeTitle: (slug: string) => `Supprimer ${slug} ?`,
  removeDetail: "L'application, ses volumes et le worktree sont supprimés. La branche est conservée.",
  removed: (slug: string) => `Atelier ${slug} supprimé.`,
  actionsColumn: "Actions",
  moreActions: (name: string) => `Autres actions sur ${name}`,
  noActionStale: "Aucune action : l'environnement ne répond pas.",
  open: "Ouvrir",
  openName: (slug: string) => `Ouvrir ${slug}`,
  openAsked: "Ouverture demandée dans le navigateur.",
  notRunning: "L'application ne tourne pas : pas d'URL à ouvrir.",
  nothingToOpen: "Pas d'URL à ouvrir.",
  workspaceLog: "Journaux",
  workspaceLogName: (slug: string) => `Journaux de ${slug}`,
  restart: "Redémarrer",
  restartName: (slug: string) => `Redémarrer ${slug}`,
  relaunch: "Relancer le démarrage",
  relaunchName: (slug: string) => `Relancer le démarrage de ${slug}`,
  restarted: (slug: string) => `Atelier ${slug} démarré.`,
  deleteName: (slug: string) => `Supprimer ${slug}`,
  probe: "Tester",
  probeName: (address: string) => `Tester ${address}`,
  probing: "Test en cours…",
  responds: (status: number | null) => (status === null ? "Répond" : `Répond (${status})`),
  silentUrl: (status: number | null) => (status === null ? "Ne répond pas" : `Ne répond pas (${status})`),
  urlAnswer: "Réponse de l'URL",
  removeLeftover: "Supprimer",
  removeWorktreeName: (path: string) => `Supprimer le worktree ${path}`,
  removeWorktreeTitle: "Supprimer ce worktree ?",
  removeWorktreeDetail: (path: string) => `Le dossier ${path} est supprimé. La branche est conservée. Un worktree qui a des modifications non commitées est refusé.`,
  worktreeRemoved: "Worktree supprimé.",
  removeRouteName: (address: string) => `Supprimer l'URL ${address}`,
  removeRouteTitle: "Supprimer cette URL ?",
  removeRouteDetail: (address: string) => `La route ${address} n'est plus servie par le proxy de l'environnement.`,
  routeRemoved: "URL supprimée.",
  noAddress: "Route sans adresse : à retirer sur la machine.",
  removeEnvironment: "Retirer l'environnement",
  removeEnvironmentTitle: (name: string) => `Retirer ${name} ?`,
  removeEnvironmentDetail: "Spillway n'y accède plus depuis ce poste et oublie sa clé d'hôte. Rien n'est effacé sur la machine.",
  environmentRemoved: (name: string) => `Environnement ${name} retiré.`,
  cannotRemoveLocal: "L'environnement local est ce poste : il ne peut pas être retiré.",
  runChecks: "Vérifier la connexion",
  checked: "Vérifications refaites.",
  stopTask: "Arrêter la tâche",
  stopTitle: (title: string) => `Arrêter « ${title} » ?`,
  stopDetail: "La session de l'agent est arrêtée. L'atelier reste.",
  stopped: "Tâche arrêtée.",
  retried: "Tâche remise en attente.",
  approved: "Tâche validée.",
  markedRead: "Notification marquée comme lue.",
  markedUnread: "Notification marquée comme non lue.",
  missing: (names: string) => `Sans réponse, rien n'est affiché pour : ${names}.`,
  orchestratorState: { running: "En marche", stopped: "Arrêté", unknown: "État inconnu" },
  noOrchestrator: "Aucun orchestrateur.",
  taskColumns: ["Tâche", "Projet", "État", "Modèle", "Environnement d'exécution", "Atelier", "Liens"],
  /** Only a task still waiting has its branch to create: after that, an unknown one is left out. */
  branchLevel: (branch: string | null, level: number, waiting: boolean) =>
    [branch ?? (waiting ? "branche à créer" : null), `niveau ${level}`].filter(Boolean).join(" · "),
  noWorkspaceYet: "Aucun",
  noCard: "Sans carte",
  trelloCard: "Carte Trello",
  prNumber: (number: number) => `PR #${number}`,
  reviewUrl: "Atelier de revue",
  level5Pending: "Niveau 5 à valider",
  noResultFound: "Aucun résultat",
  noTaskMatches: "Aucune tâche ne correspond à ces filtres.",
  orchestratorTabs: "Orchestrateur",
  tabTasks: "Tâches",
  tabProjects: "Projets",
  tabProcesses: "Processus",
  processColumns: ["Processus", "Emplacement", "État", "Depuis", "Projets gérés"],
  workstation: "Poste de travail",
  serviceOn: (environment: string) => `Service sur ${environment}`,
  activeOrchestrator: "Actif",
  orchestratorRuns: (where: string, since: string | null, running: number) =>
    `${where}${since ? ` depuis ${since}` : ""}. ${running} tâche${running > 1 ? "s" : ""} en cours.`,
  processNote: "Le processus du poste, démarré par Spillway, s'arrête quand vous quittez Spillway. Le service d'un environnement distant continue sans le poste.",
  retryTaskName: "Relancer la tâche",
  retryBlocked: "Son atelier n'est pas en marche : relancez d'abord l'atelier.",
  approveLevel5: "Valider le niveau 5",
  level5Title: "Niveau 5 : votre validation est demandée",
  taskFailedTitle: "La tâche a échoué",
  reviewWaiting: (reviewer: string) => `${reviewer} doit relire ce travail avant la fusion.`,
  reviewWaitingTitle: "Revue en attente",
  stepFinished: "(fait)",
  stepCurrent: "(en cours)",
  progressBar: "Avancement de la tâche",
  noResultYet: "Pas de résultat : la tâche n'est pas terminée.",
  filesChanged: "Fichiers modifiés",
  filesDetail: "Détail des fichiers",
  tests: "Tests",
  links: "Liens",
  cardList: (list: string, id: string) => `Liste « ${list} » · ${id}`,
  noCardLinked: "Aucune carte liée",
  noPullRequest: "Aucune pull request pour l'instant",
  noReviewWorkspace: "Aucun atelier lié à cette tâche",
  reviewOn: (slug: string, environment: string) => `${slug} sur ${environment} · pour tester le travail avant la fusion`,
  reviewer: "Relecteur",
  notInReview: "Pas encore en revue",
  remarks: "Remarques",
  details: "Détails",
  type: "Type",
  automatic: "Automatique",
  started: "Démarrée",
  notStarted: "Pas encore",
  attemptColumns: ["N°", "Modèle", "Tests"],
  noAttempt: "Aucune tentative.",
  attemptNote: "Après 2 échecs (tests rouges, relecture refusée), la tâche monte d'un niveau ; le niveau 5 demande votre validation. Si plus aucun modèle n'est disponible, elle attend la remise à zéro des quotas ou votre arbitrage : jamais de descente.",
  noTask: "Aucune tâche.",
  filterState: "État",
  allStates: "Tous les états",
  taskCount: (count: number) => `${count} tâche${count > 1 ? "s" : ""}`,
  allTasks: "Toutes les tâches",
  unknownTask: "Cette tâche n'est pas connue.",
  waitsFor: (what: string) => `Attend : ${what}`,
  instructions: "Consignes",
  progress: "Avancement",
  percent: (value: number) => `${value} %`,
  current: "En cours",
  level: "Niveau",
  model: "Modèle",
  agent: "Agent",
  noModel: "Pas encore choisi",
  workspace: "Atelier",
  pullRequest: "Pull request",
  card: "Carte",
  review: "Revue",
  result: "Résultat",
  fileChange: (added: number, removed: number) => `+${added} −${removed}`,
  attempts: "Tentatives",
  attempt: (number: number, model: string, outcome: string) => `Tentative ${number} · ${model} · ${outcome}`,
  taskLog: "Journal de la tâche",
  noTaskLog: "Aucune ligne pour l'instant.",
  allAgents: "Tous les agents",
  eventType: "Type d'événement",
  allTypes: "Tous les types",
  severityFilter: "Gravité",
  journalLevels: { ok: "Réussi", info: "Info", warning: "Attention", danger: "Erreur" },
  allSeverities: "Toutes les gravités",
  eventCount: (count: number) => `${count} événement${count > 1 ? "s" : ""}`,
  noEventMatches: "Aucun événement ne correspond à ces filtres.",
  openTask: (title: string) => `Ouvrir la tâche ${title}`,
  openOrchestrator: "Ouvrir l'orchestrateur",
  noProjectTask: "Aucune tâche",
  shortcutsTitle: "Raccourcis clavier",
  shortcutsTable: "Tableau des raccourcis",
  providersTable: "Tableau des fournisseurs",
  shortcutsEnabled: "Activer les raccourcis « g puis une lettre »",
  then: "puis",
  goTo: (section: string) => `Aller à ${section}`,
  actionName: {
    palette: "Ouvrir la palette de commandes",
    "task-new": "Nouvelle tâche",
    help: "Aide sur les raccourcis",
    "context-help": "Ouvrir ou fermer l'aide de cet écran",
  },
  backName: "Retour à l'écran précédent",
  breadcrumb: "Fil d'Ariane",
  help: "Aide",
  helpName: "Aide de cet écran",
  whatToDo: "Que faire ?",
  bell: (count: number) =>
    count === 0 ? "Notifications, aucune non lue" : `Notifications, ${count} non lue${count > 1 ? "s" : ""}`,
  bellTitle: "Notifications",
  bellUnread: (count: number) => (count === 0 ? "Tout est lu" : `${count} non lue${count > 1 ? "s" : ""}`),
  allOfThem: "Voir toutes les notifications",
  closeToast: "Fermer",
  sidebarBar: "Navigation et lecture",
  forwardName: "Écran suivant",
  windowControls: "Fenêtre",
  minimize: "Réduire la fenêtre",
  maximize: "Agrandir la fenêtre",
  restore: "Restaurer la fenêtre",
  closeWindow: "Fermer la fenêtre",
  hideSidebar: "Masquer le menu",
  pinSidebar: "Garder le menu affiché",
  showSidebar: "Afficher le menu",
  sidebarWidth: "Largeur du menu",
  sidebarIcons: "Icônes seules",
  sidebarPixels: (width: number) => `${width} pixels`,
  clientVersion: (version: string) => `spillway ${version}`,
  clientName: "spillway (ce poste)",
  keyFor: (action: string) => `Touche pour ${action}`,
  keyInvalid: "Une lettre ; hors « g puis », aussi / ou ?, mais pas g.",
  keyTaken: (key: string, action: string) => `« ${key} » est déjà prise : ${action}.`,
  keySaved: (action: string, key: string) => `Touche « ${key} » enregistrée pour ${action}.`,
  resetKeys: "Rétablir les touches par défaut",
  keysReset: "Touches par défaut rétablies.",
  welcome: "Premiers pas",
  skipStep: "Passer cette étape",
  needsEnvironment: "Il manque un environnement joignable avec le rôle dev.",
  needsGithub: "Aucun compte GitHub n'est lié.",
  addEnvironment: "Ajouter un environnement",
  linkGithub: "Lier un compte GitHub",
  newProject: "Ajouter un projet",
  testConnection: "Tester la connexion",
  connecting: "Connexion en cours…",
  connected: (version: string) => `Connexion réussie, version ${version}. Rien n'est encore ajouté.`,
  fingerprint: "Empreinte de la clé d'hôte",
  howToCheck: "Sur la machine, comparez avec le résultat de : ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub",
  confirmFingerprint: "Cette empreinte est bien celle de la clé de cette machine",
  confirmFirst: "Cochez d'abord la confirmation de l'empreinte.",
  blockedAfter: (reason: string) => `Ajout possible, mais toutes les actions resteront bloquées : ${reason}`,
  add: "Ajouter",
  addAnyway: "Ajouter quand même",
  adding: "Ajout en cours…",
  environmentAdded: (name: string) => `${name} ajouté.`,
  githubAbout: "Le jeton reste dans le trousseau de ce poste : il n'est jamais affiché.",
  githubChecking: "Vérification du lien…",
  githubLinked: (login: string) => `Compte lié : ${login}`,
  githubFirst: "Aucun compte GitHub n'est lié.",
  visibility: "Visibilité",
  publicRepository: "Public",
  privateShort: "Privé",
  noTarget: "Aucun environnement joignable n'a le rôle dev.",
  copyValue: (value: string) => `Copier ${value}`,
  unlinkGithub: "Délier le compte GitHub",
  unlinkTitle: "Délier le compte GitHub ?",
  unlinkDetail: "Les jetons sont effacés de ce poste. Les dépôts et les clés de déploiement restent.",
  unlinked: "Compte GitHub délié.",
  revoke:
    "Pour révoquer aussi l'accès sur GitHub : Settings > Applications > Authorized GitHub Apps > Revoke. Pour retirer l'application d'un compte : Settings > Applications > Installed GitHub Apps > Configure > Uninstall.",
  repositories: "Dépôts accessibles",
  repositoriesLoading: "Lecture des dépôts…",
  noGithubRepository: "Aucun dépôt accessible.",
  appNotInstalled: "L'application GitHub n'est installée sur aucun compte : installez-la depuis sa page sur GitHub.",
  repositoryChoiceColumns: ["Choix", "Dépôt", "Visibilité", ".spillway/"],
  chooseRepository: (repository: string) => `Choisir ${repository}`,
  spillwayUnknown: "inconnu",
  previousPage: "Page précédente",
  nextPage: "Page suivante",
  steps: "Étapes du déploiement",
  abandon: "Abandonner",
  abandonOne: (repository: string, environment: string) => `Abandonner ${repository} sur ${environment}`,
  abandonTitle: (repository: string, environment: string) =>
    `Abandonner le déploiement de ${repository} sur ${environment} ?`,
  abandonDetail:
    "Seul le suivi est retiré. Le dépôt, la clé de déploiement, le clone et ce qui est sur l'environnement restent.",
  abandoned: "Déploiement abandonné.",
  deployTo: (repository: string) => `Déployer ${repository} sur un environnement`,
  unfinished: "Déploiements incomplets",
  nextStep: {
    adopt: "à adopter Spillway",
    key: "clé de déploiement à ajouter",
    clone: "à cloner",
    workspace: "premier atelier à démarrer",
    done: "déployé",
  },
  resumeShort: "Reprendre",
  resume: (repository: string, environment: string) => `Reprendre ${repository} sur ${environment}`,
  firstSteps: "Aucun projet pour l'instant.",
  search: "Chercher ou agir",
  searchKeys: "Ctrl K",
  palette: "Palette de commandes",
  paletteSearch: "Aller à, créer, rechercher…",
  paletteResults: "Résultats",
  results: (count: number) => `${count} résultat${count > 1 ? "s" : ""}`,
  /** Of the palette. */
  categories: {
    actions: "Actions",
    navigation: "Navigation",
    environments: "Environnements",
    projects: "Projets",
    workspaces: "Ateliers",
    tasks: "Tâches",
    documentation: "Documentation",
  },
  statusBar: "État des environnements",
  workspacesUnit: "ateliers",
  statusRuns: (used: number, limit: number | string) => `runs ${used}/${limit}`,
  statusVersion: (version: string) => `version ${version}`,
  statusTasks: (running: number, waiting: number) => `Orchestrateur : ${running} en cours, ${waiting} en attente`,
  unreachableTitle: (name: string) => `${name} est injoignable.`,
  unreachableWhatNext: "Vérifiez qu'il est allumé et que ce poste peut le joindre.",
  staleSince: "Les données affichées sont périmées : elles datent du",
  incompatibleTitle: (name: string) => `Version incompatible sur ${name} : actions bloquées.`,
  incompatibleWhatNext: "Mettez Spillway à jour du côté indiqué ci-dessous.",
  unreadBadge: (count: number) => `, ${count} non lue${count > 1 ? "s" : ""}`,
  notificationFilter: "Filtre des notifications",
  unread: (count: number) => `Non lues (${count})`,
  allNotifications: (count: number) => `Toutes (${count})`,
  markAllRead: "Tout marquer comme lu",
  markedAllRead: "Notifications marquées comme lues.",
  noUnread: "Aucune notification non lue.",
  groupsAbout: "Un groupe réunit les projets (dépôts) d'un même produit autour d'un contexte partagé. Facultatif : un projet peut n'appartenir à aucun groupe.",
  notificationsAbout: "Ce qui demande votre attention ou s'est terminé : seuils dépassés, runs et tâches en échec, ateliers, PR fusionnées, mises à jour. Le détail complet reste dans le Journal.",
  runnersAbout: "Le travail de calcul que les environnements dev envoient ailleurs : vérifications, tests… Chaque exécution est un run ; un runner en traite jusqu'à sa limite en parallèle, dans l'ordre d'arrivée.",
  projectOn: (project: string, environment: string) => `${project} sur ${environment}`,
  groupColumns: ["Groupe", "Projets", "Ateliers", "Contexte partagé"],
  ungrouped: "Hors groupe :",
  newTask: "Nouvelle tâche",
  taskTargetGone: "Le projet choisi ne peut plus recevoir de tâche : son orchestrateur ne le gère plus ou ne répond pas. Choisissez-en un autre, ou attendez.",
  targetName: (project: string, orchestrator: string) => `${project} (orchestrateur ${orchestrator})`,
  taskTitle: "Titre",
  keyColumn: "Clé de déploiement",
  checkKey: "Tester",
  checkKeyName: (project: string, environment: string) => `Tester la clé de ${project} sur ${environment}`,
  keyChecking: "Vérification en cours…",
  keyAbsent: "Absente",
  rotateKey: (repository: string, environment: string) =>
    `Nouvelle clé : spillway project key ${repository} --env ${environment} --rotate`,
  failedTitle: "Le démarrage a échoué",
  logSource: "Source",
  allSources: "Tout",
  failedWhatNext: "Corrigez la cause (voir les journaux), puis relancez le démarrage.",
  linkedTask: "Tâche liée",
  noLinkedTask: "Aucune (atelier créé à la main)",
  clearFilters: "Effacer les filtres",
  linkedTaskUnknown: (names: string) => `Aucune connue ; sans réponse : ${names}`,
  taskTypeLabel: "Type de tâche",
  levelHint: "Le niveau fixe les modèles possibles. Le niveau 5 attend votre validation.",
  language: "Langage (facultatif)",
  executionEnvironment: "Environnement d'exécution",
  createTask: "Créer la tâche",
  taskCreated: "Tâche créée.",
  saveThresholds: "Enregistrer les seuils",
  rubricsLabel: "Rubriques de configuration",
  rubrics: { github: "GitHub", providers: "Fournisseurs de modèles", orchestrator: "Orchestrateur", approvals: "Approbations", versions: "Versions", limits: "Limites", alerts: "Seuils d'alerte", notifications: "Notifications et zone de notification", display: "Affichage", shortcuts: "Raccourcis clavier" },
  workspaceLimits: "Ateliers simultanés = agents en parallèle",
  workspaceLimitsNote: "Chaque environnement a un nombre maximal d'ateliers en même temps. Un seul agent travaille dans un atelier : cette limite est aussi celle des agents en parallèle. Un atelier en échec compte tant qu'il n'est pas supprimé.",
  noLimit: "Aucun environnement.",
  limitColumns: ["Environnement", "Limite", "Utilisation", "Qui la fixe"],
  limitOf: (environment: string) => `Limite de ${environment}`,
  runLimitOf: (environment: string) => `Runs en parallèle sur ${environment}`,
  saveLimit: "Enregistrer",
  requestLimit: "Demander",
  saveLimitName: (environment: string) => `Enregistrer la limite de ${environment}`,
  requestLimitName: (environment: string) => `Demander la limite de ${environment}`,
  saveRunLimitName: (environment: string) => `Enregistrer la limite de runs de ${environment}`,
  requestRunLimitName: (environment: string) => `Demander la limite de runs de ${environment}`,
  limitSaved: "Limite enregistrée.",
  limitRequested: (environment: string) => `Demande envoyée : le service de ${environment} l'applique.`,
  rootCeiling: (ceiling: number) => `Plafond fixé en root : ${ceiling}`,
  setByYou: "Vous : vous administrez ce poste.",
  setUnderCeiling: "Vous, dans la limite du plafond fixé par l'administrateur système (root). Le service spillway-env-update applique la demande.",
  runLimits: "Runs en parallèle (runners)",
  runLimitsNote: "Nombre maximal de runs qu'un runner exécute en même temps ; les suivants attendent dans sa file.",
  runLimitColumns: ["Runner", "Limite", "En cours"],
  thresholdsNote: "Quand le CPU ou la mémoire d'un environnement atteint son seuil, une alerte s'affiche. Affichage seulement : rien n'est bloqué. Ces réglages restent dans la configuration du client, sur ce poste.",
  globalThresholds: "Seuils globaux (par défaut)",
  ownThresholds: "Seuils par environnement",
  thresholdColumns: ["Environnement", "CPU (%)", "Mémoire (%)", "Actions"],
  ownThresholdLabel: (measure: string, environment: string) => `Seuil ${measure} de ${environment} (%)`,
  globalValue: (value: number) => `global ${value}`,
  saveOwn: "Enregistrer",
  saveOwnName: (environment: string) => `Enregistrer les seuils de ${environment}`,
  emptyFollows: "Champ vide : le seuil global s'applique.",
  editLimits: "Modifier les limites",
  thresholdsSaved: "Seuils enregistrés.",
  thresholdLabel: (measure: string) => `Seuil ${measure} (%)`,
  testProviders: "Tester les fournisseurs",
  providersTested: "Fournisseurs testés.",
  notTested: "Non testé",
  saveFailed: "L'enregistrement a échoué.",
  thresholdsTitle: "Seuils d'alerte",
  providersTitle: "Fournisseurs de modèles",
  providerColumns: ["Fournisseur", "Environnement", "Accès", "Installé", "Connecté", "Quota", "Remarque", "Actions"],
  yes: "Oui",
  no: "Non",
  versionsTitle: "Versions",
  issue: {
    commands: (count: number) => `${count} commande${count > 1 ? "s" : ""} à approuver`,
    commandsDetail: (list: string, environment: string) =>
      `${list}, sur ${environment} : à relire avant leur prochain lancement.`,
    taskFailed: (title: string) => `Tâche en échec : ${title}`,
    taskApproval: (title: string) => `Validation attendue : ${title}`,
    taskReview: (title: string) => `Revue en attente : ${title}`,
    keyRevoked: (project: string) => `Clé de déploiement révoquée : ${project}`,
    githubRules: (count: number, project: string) =>
      `${plural(count, "règle GitHub", "règles GitHub")} à corriger : ${project}`,
    keyRevokedDetail: (environment: string) => `Sur ${environment}, les échanges avec GitHub échoueront.`,
    stale: (name: string) => `Environnement ${name} injoignable`,
    absent: (name: string) => `spillway-env absent de ${name}`,
    incompatible: (name: string) => `Version incompatible sur ${name}`,
    error: (name: string) => `Erreur sur ${name}`,
    unconfirmed: (name: string) => `Clé d'hôte à confirmer : ${name}`,
    limit: (name: string) => `Limite d'ateliers atteinte sur ${name}`,
    limitDetail: (used: number, limit: number) => `${used}/${limit} ateliers.`,
    threshold: (measure: string, name: string) => `${measure} de ${name} au-dessus du seuil`,
    thresholdDetail: (value: number, limit: number) => `${value} % pour un seuil de ${limit} %.`,
    failed: (slug: string) => `Atelier en échec : ${slug}`,
    containers: (slug: string) => `Conteneurs au-dessus de leurs limites : ${slug}`,
    check: (name: string) => `Vérification en échec sur ${name}`,
    warning: (name: string) => `Avertissement de ${name}`,
    update: (name: string, version: string) => `Mise à jour ${version} non faite sur ${name}`,
  },
};

/** The overview. */
export const overviewText = {
  nothingWaiting: "Rien en attente",
  tasksTile: "Tâches",
  tasksDetail: (waiting: number, review: number) =>
    `en cours · ${waiting} en attente · ${review} en revue`,
  allEnvironments: "Tous les environnements",
  unanswered: (count: number) => `${count} environnement${count > 1 ? "s" : ""} sans réponse`,
  staleAt: (when: string) => `périmé · ${when}`,
  waitingRuns: (count: number) => `+${count} en attente`,
  projectTasks: { running: "en cours", waiting: "en attente", review: "en revue", publish: "à publier", failed: "en échec" },
  attentionCount: (count: number) => `(${count})`,
  see: {
    environment: "Voir l'environnement",
    versions: "Voir les versions",
    workspace: "Voir l'atelier",
    task: "Voir la tâche",
    project: "Voir le projet",
    approvals: "Relire et approuver",
  },
  seeAbout: (label: string, title: string) => `${label} : ${title}`,
};

/** The journal. */
const attemptCount = (count: number) => `${count} tentative${count > 1 ? "s" : ""}`;
export const journalText = {
  unreadableTitle: "Des lignes du journal sont illisibles.",
  unreadable: (environment: string, lines: number) => `${environment} : ${lines} ligne${lines > 1 ? "s" : ""}`,
  unreadableWhy: "Elles ne sont pas affichées : elles viennent d'une version plus récente de Spillway, ou le fichier est abîmé.",
  nothingRead: "Aucun événement n'a pu être lu.",
  openEnvironment: (name: string) => `Ouvrir l'environnement ${name}`,
  start: (task: string, model: string, level: number) =>
    `Tâche « ${task} » démarrée avec ${model}, niveau ${level}`,
  finish: (task: string, outcome: string, attempts: number) => {
    if (outcome === "done") return `Tâche « ${task} » terminée après ${attemptCount(attempts)}`;
    const why = outcome === "quota" ? "interrompue par un quota" : `en échec (${outcome})`;
    return `Tâche « ${task} » ${why} après ${attemptCount(attempts)}`;
  },
  review: (task: string, verdict: string, reviewer: string) => {
    const said = { accepted: "acceptée", changes: "à corriger", rejected: "refusée" }[verdict] ?? verdict;
    return `Revue de « ${task} » : ${said}, par ${reviewer}`;
  },
  approve: (task: string, level: number, by: string) =>
    `Niveau ${level} de « ${task} » validé par ${by}`,
};

/** The configuration. */
export const githubSetupText = {
  name: "Configurer GitHub",
  end: "GitHub est prêt",
  fourSteps: "Quatre étapes, à faire une seule fois",
  why: "Spillway ouvre les bonnes pages, remplit ce qu'il peut et vérifie chaque étape. L'app créée n'appartient qu'à vous : personne d'autre n'a accès à vos dépôts.",
  started: "Configuration commencée",
  resume: (count: number) =>
    `${plural(count, "étape vérifiée", "étapes vérifiées")} sur 4. Vous reprenez là où vous en étiez.`,
  takeUp: "Reprendre la configuration",
  yours: "Votre GitHub App",
  clientId: "Client ID",
  clientHint: "Ce n'est pas un secret. Il est enregistré sur ce poste.",
  change: "Changer d'app",
  fromVariable: "Fixé par la variable SPILLWAY_GITHUB_CLIENT_ID : retirez-la pour choisir l'app ici.",
  steps: {
    app: {
      short: "Créer l'app",
      title: "Créez votre app GitHub",
      say: "Le formulaire s'ouvre déjà rempli, permissions comprises.",
      todo: ["Cochez **Enable Device Flow**.", "Cliquez sur **Create GitHub App**, tout en bas."],
      action: "Ouvrir le formulaire",
      manual: "J'ai créé l'app",
      ok: "App créée.",
      picture: "Le reste est déjà rempli.",
    },
    client: {
      short: "Client ID",
      title: "Collez le Client ID de l'app",
      say: "Il est affiché en haut de la page de l'app que vous venez de créer.",
      action: "Vérifier",
      waiting: "Vérification auprès de GitHub…",
      empty: "Collez d'abord le Client ID.",
      malformed: "Ce texte ne ressemble pas à un Client ID. Il commence en général par « Iv ».",
      ok: "Client ID reconnu, Device Flow activé.",
      picture: "Page General de votre app.",
    },
    link: {
      short: "Lier le compte",
      title: "Liez votre compte",
      say: "Collez ce code sur la page GitHub, puis autorisez votre app.",
      action: "Copier le code et ouvrir GitHub",
      waiting: "En attente de votre autorisation sur GitHub…",
      ok: (login: string) => `Compte ${login} lié. Le jeton reste dans le trousseau de ce poste.`,
      picture: "Deux clics, l'un après l'autre.",
    },
    install: {
      short: "Installer l'app",
      title: "Choisissez les dépôts de Spillway",
      say: "Votre app ne voit que les dépôts où vous l'installez.",
      todo: [
        "À côté de votre app, cliquez sur **Edit**, puis sur **Install App** dans le menu.",
        "Cliquez sur **Install** à côté de votre compte.",
        "Choisissez **All repositories**, ou **Only select repositories**, puis **Install**.",
      ],
      action: {
        absent: "Ouvrir vos apps",
        suspended: "Ouvrir les installations",
        missing: "Ouvrir les permissions de l'app",
      },
      waiting: "En attente de GitHub…",
      stopped: (minutes: number) =>
        `Rien n'a changé sur GitHub en ${minutes} minutes : Spillway a arrêté de vérifier. Terminez l'étape sur GitHub, puis vérifiez à nouveau.`,
      check: "Vérifier à nouveau",
      ok: (repositories: number, creates: boolean) =>
        `App installée sur ${plural(repositories, "dépôt", "dépôts")}, ${
          creates
            ? "permissions complètes."
            : "avec les permissions de lecture et de pull request. GitHub ne dit pas si elle peut créer un dépôt : ce sera vérifié à la première création."
        }`,
      picture: "Le choix se change plus tard.",
    },
  },
  problem: (problem: InstallProblem) => {
    if (problem.kind === "absent") return "L'app n'est plus installée.";
    if (problem.kind === "suspended") {
      return `L'installation de l'app sur ${problem.account} est suspendue. Rétablissez-la dans ses réglages, tout en bas de la page.`;
    }
    const names = problem.missing.map((name) => permissionNames[name] ?? `« ${name} »`).join(", ");
    return `L'app est installée sur ${problem.account}, mais il lui manque : ${names}. Ajoutez-le dans « Permissions & events », enregistrez, puis acceptez la demande sur GitHub.`;
  },
};
/** As written on GitHub's pages, with the level Spillway needs. */
const permissionNames: Record<string, string> = {
  metadata: "« Metadata » en lecture",
  contents: "« Contents » en lecture",
  pull_requests: "« Pull requests » en écriture",
  repository_creation: "« Repository creation » en écriture",
};
export const settingsText = {
  linkedAccount: "Compte lié",
  token: "Jeton d'accès",
  linkState: "État du lien",
  linkStates: { valid: "Valide", lost: "Refusé par GitHub", unknown: "Non vérifié" },
  linkCheckedAt: (time: string) => `vérifié à ${time}`,
  checkLink: "Vérifier le lien",
  linkValid: "Le lien avec GitHub est valide.",
  permissions: "Autorisations",
  permissionsGiven: "Lecture des dépôts choisis, création de dépôts, pull requests",
  permissionsUnsure: "Lecture des dépôts choisis, pull requests. GitHub ne dit pas si l'app peut créer un dépôt.",
  tokenKept: "Jamais affiché : il reste sur ce poste, dans le trousseau du système.",
  githubFirstWhy: "Sans compte lié, vous ne pouvez ni créer ni lier de dépôt.",
  deployKeys:
    "Aucun environnement, poste compris, ne donne votre accès GitHub aux agents : chacun reçoit une clé de déploiement par dépôt.",
  subscriptions:
    "Aucun paiement à l'usage : seulement les abonnements déjà payés et les accès gratuits.",
  programsTable: "Tableau des versions",
  programColumns: ["Programme", "Emplacement", "Installée", "État", "Actions"],
  programState: {
    current: "À jour",
    different: "Différente du client",
    incompatible: "Incompatible (contrat)",
    unknown: "Inconnu : environnement injoignable",
  },
  autoUpdateTitle: "Mise à jour automatique",
  autoUpdateTable: "Tableau de la mise à jour automatique",
  autoUpdateColumns: ["Environnement", "Mode"],
  fontLicences: "Polices incluses",
  fontLicence: (font: string) => `Licence de ${font} (SIL OFL 1.1)`,
  action: "Action",
  shortcut: "Raccourci",
  edit: "Modifier",
  editName: (action: string) => `Modifier : ${action}`,
  restore: "Par défaut",
  restoreName: (action: string) => `Par défaut : ${action}`,
  changed: "modifié",
  fixed: "fixe",
  fixedKeys: [
    ["Ctrl K", "Ouvrir la palette de commandes, toujours"],
    ["Alt ←", "Revenir à l'écran précédent"],
    ["Alt →", "Aller à l'écran suivant"],
    ["F5", "Actualiser les données"],
    ["Ctrl B", "Masquer ou afficher le menu"],
    ["Ctrl molette", "Agrandir ou réduire l'affichage"],
    ["Ctrl + / Ctrl −", "Agrandir ou réduire l'affichage"],
    ["Ctrl 0", "Revenir à 100 %"],
    ["Échap", "Fermer la fenêtre, le panneau ou la palette"],
    ["Tab / Maj Tab", "Naviguer entre les éléments"],
  ] as [string, string][],
};

/** Configuration › Affichage. */
export const displayText = {
  zoom: "Zoom",
  percent: (value: number) => `${value}\u00a0%`,
  in: "Agrandir l'affichage",
  out: "Réduire l'affichage",
  reset: "Revenir à 100\u00a0%",
  wheel: "molette",
  and: "et",
  anywhere: "marchent sur tous les écrans.",
  back: "revient à 100\u00a0%.",
  said: (value: number) => `Zoom ${value}\u00a0%`,
  colour: "Couleur principale",
  colours: { pink: "Rose", violet: "Violet", blue: "Bleu", cyan: "Cyan", green: "Vert", yellow: "Jaune", orange: "Orange" } satisfies Record<Accent, string>,
  preview: "Aperçu avec les couleurs d'état",
  gauge: "Exemple de jauge, à 62\u00a0%",
  states: { ok: "Joignable", warning: "Seuil atteint", danger: "Injoignable", info: "En cours" },
  unchanged: "Les couleurs d'état (succès, avertissement, erreur, information) ne changent pas.",
  shifts: {
    blue: "Avec le bleu, l'information passe au cyan pour rester reconnaissable.",
    green: "Avec le vert, le succès passe au turquoise pour rester reconnaissable.",
    yellow: "Avec le jaune, l'avertissement passe à l'orange et l'erreur à un rouge plus rosé.",
    orange: "Avec l'orange, l'avertissement passe au jaune et l'erreur à un rouge plus rosé.",
  } as Partial<Record<Accent, string>>,
};

/** Configuration › Orchestrateur, Versions and the providers' quota. */
export const configurationText = {
  defaultsTitle: "Valeurs par défaut de l'orchestrateur",
  newProjectOrchestrator: "Où tourne l'orchestrateur d'un nouveau projet",
  newProjectHint:
    "Chaque projet peut ensuite choisir autre chose (écran Orchestrateur).",
  serviceOn: (environment: string) => `Service sur ${environment}`,
  defaultExecution: "Environnement d'exécution par défaut des tâches",
  firstWithRoom: "Automatique (le premier environnement dev avec un emplacement libre)",
  notListed: (environment: string) => `${environment} (plus proposé)`,
  defaultSaved: "Valeur par défaut enregistrée.",

  available: (version: string) => `La version ${version} est disponible`,
  availableDetail:
    "Une seule version pour tous les programmes. Chaque environnement vérifie la signature et la somme de contrôle avant tout remplacement, et ne revient jamais à une version plus ancienne. L'application de bureau ne se met pas à jour d'ici : téléchargez le fichier de la nouvelle version.",
  upToDate: "Tout est à jour",
  noUpdate: "Aucune mise à jour disponible.",
  someUnknown: "Certaines versions sont inconnues.",
  nothingPublished: "Aucune version publiée.",
  checking: "Recherche d'une nouvelle version…",
  checkFailed: "Impossible de savoir si une version plus récente est publiée.",
  updateAll: (version: string) => `Tout mettre à jour vers ${version}`,
  updateAllTitle: (version: string) => `Mettre à jour vers ${version} ?`,
  updateAllDetail:
    "spillway-env et spillway-orchestrator se mettent à jour ensemble, quand aucun agent ne tourne. Les ateliers restent en place, mais les actions peuvent être indisponibles quelques instants. L'application de bureau n'est pas remplacée : si la nouvelle version change de contrat, ses actions seront bloquées jusqu'à ce que vous la mettiez à jour.",
  updated: "Mise à jour",
  notUpdated: "Ne seront pas mis à jour",
  confirmUpdate: "Mettre à jour",
  allDone: (version: string) => `Mise à jour vers ${version} demandée.`,
  someFailed: (failures: string[]) => failures.join(" · "),
  updateTo: (version: string) => `Mettre à jour vers ${version}`,
  updateToName: (version: string, environment: string) => `Mettre à jour vers ${version} : ${environment}`,
  updatedOn: (environment: string, version: string) => `${environment} est à jour (${version}).`,
  requestedOn: (environment: string) =>
    `Mise à jour demandée sur ${environment} : signature et somme de contrôle vérifiées avant remplacement.`,
  updateAvailable: "Mise à jour disponible",
  updateAvailableTo: (version: string) => `Mise à jour disponible (${version})`,
  lastRequest: (version: string, state: string) => `Mise à jour vers ${version} : ${state}`,
  autoUpdateNote: "Appliquée seulement quand aucun agent ne tourne. Sur un environnement distant, le mode est AUTO_UPDATE dans environment.conf (root) : lecture seule ici.",
  noLocalAutoUpdate: "Ce poste se met à jour à la demande : la mise à jour automatique n'y existe pas encore.",
  fixedByRoot: "fixé en root",
  noQuota: "Non renseigné",
  access: { free: "Gratuit", subscription: "Abonnement" },
  unknownAccess: "Non renseigné",
  test: "Tester",
  testName: (provider: string, environment: string) => `Tester ${provider} sur ${environment}`,
  testedOn: (provider: string, environment: string, connected: boolean) =>
    connected
      ? `${provider} testé sur ${environment} : connecté.`
      : `${provider} testé sur ${environment} : pas connecté, sa commande de test a échoué. Connectez l'outil dans un terminal de cet environnement, puis testez à nouveau.`,
  notAnswered: (provider: string, environment: string) =>
    `${environment} n'a pas répondu : ${provider} n'y a pas été testé. Si le problème persiste, mettez à jour son spillway-env.`,
  noTestCommand: (provider: string, environment: string) =>
    `${provider} n'a pas été testé sur ${environment} : aucune commande de test n'y a été lancée.`,
  testedExcept: (environments: string[]) => `Fournisseurs testés, sauf sur : ${environments.join(", ")}.`,
  unansweredList: "Environnements sans réponse sur leurs fournisseurs",
  silent: (environment: string) => `${environment} : injoignable, ses fournisseurs ne sont pas connus.`,
  refusedProviders: (environment: string) =>
    `${environment} : n'a pas donné ses fournisseurs. Cause possible : un spillway-env trop ancien pour les clés quota, note ou models refuse tout son providers.toml. Mettez-le à jour, ou retirez ces clés.`,
  matrixTitle: "Matrice des modèles",
  matrixNote:
    "Un niveau de difficulté = un niveau de modèles. Dans un niveau, les accès gratuits passent d'abord, puis l'abonnement. Un modèle indisponible cède la place au suivant ; un niveau épuisé fait monter la tâche, jamais descendre. Le plus haut niveau demande une validation.",
  matrixSource: "Lue dans routing.toml sur ce poste, en lecture seule.",
  matrixColumns: ["Niveau", "Modèle", "Fournisseur", "Accès", "Code privé"],
  noMatrix: "Aucune matrice sur ce poste (routing.toml).",
  matrixFailed: "La matrice ne peut pas être lue.",
  matrixRefused: (why: string) => `La matrice ne peut pas être utilisée : ${why}`,
  singleCall: "travail en un seul appel",
  onValidation: "sur validation",
};

/** Configuration › Fournisseurs de modèles: to declare one, to change it, to remove it. */
export const providerText = {
  statesTitle: "Les trois états d'un fournisseur",
  states: [
    ["Installé", "son programme est présent sur l'environnement."],
    ["Connecté", "sa commande de test répond : le compte ou la clé de l'outil est accepté."],
    ["Déclaré à Spillway", "il est dans la liste ci-dessous, avec la commande à lancer. Lui seul reçoit des tâches."],
  ] as const,
  statesNote: "Se connecter à un outil dans un terminal ne le déclare pas à Spillway, et relancer l'application n'y change rien.",
  add: "Ajouter un fournisseur",
  noneTitle: "Aucun fournisseur déclaré à Spillway",
  none: "Même si un outil est déjà installé et connecté, Spillway ne s'en sert qu'une fois déclaré : ajoutez-le ici, sa commande vous sera montrée avant d'être enregistrée.",
  foundTitle: "Installés, mais pas déclarés à Spillway",
  foundOn: (tool: string, environment: string, path: string) => `${tool} · installé sur ${environment} (${path}) · pas déclaré`,
  declare: "Déclarer",
  declareName: (tool: string, environment: string) => `Déclarer ${tool} sur ${environment}`,
  more: (provider: string, environment: string) => `Autres actions : ${provider} sur ${environment}`,
  edit: "Modifier",
  editName: (provider: string, environment: string) => `Modifier ${provider} sur ${environment}`,
  remove: "Retirer",
  removeName: (provider: string, environment: string) => `Retirer ${provider} de ${environment}`,
  removeTitle: (provider: string, environment: string) => `Retirer ${provider} de ${environment} ?`,
  removeDetail:
    "Spillway ne lancera plus cet outil sur cet environnement. L'outil reste installé et connecté. La clé que Spillway a enregistrée pour lui est supprimée ; les domaines autorisés restent.",
  removed: (provider: string, environment: string) => `${provider} est retiré de ${environment}.`,
  removeByRoot: (provider: string, file: string) =>
    `Ce fichier appartient à root : dans un terminal de l'environnement, lancez sudoedit ${file} et supprimez la section [providers.${provider}] et celles qui en dépendent. Supprimez aussi sa clé, s'il en a une.`,
  notDeclared: (provider: string, environment: string) => `${provider} n'est pas déclaré sur ${environment} : son fichier ne contient pas cette section.`,

  declaredOn: (environments: string[]) => `Déclaré sur ${environments.join(", ")}`,
  nowhere: "Déclaré nulle part",
  privateAllowed: "Autorisé",
  privateForbidden: "Interdit",
  modelsWithout: (providers: string[]) =>
    `Des modèles de la matrice n'ont pas de fournisseur déclaré : ${providers.join(", ")}. Spillway les saute : leurs tâches vont au modèle suivant, ou montent d'un niveau.`,
  providersWithout: (providers: string[]) =>
    `Sans modèle dans la matrice, donc jamais choisis : ${providers.join(", ")}. Ajoutez leurs modèles dans routing.toml, avec ce nom de fournisseur.`,

  addTitle: "Ajouter un fournisseur de modèles",
  editTitle: (provider: string) => `Modifier le fournisseur ${provider}`,
  reviewTitle: "Relire avant d'enregistrer",
  noEnvironment: "Aucun environnement de développement ne répond : un fournisseur se déclare là où travaillent les agents.",
  environment: "Environnement",
  reading: "Lecture de l'environnement…",
  unreadable: "Les fournisseurs de cet environnement ne peuvent pas être lus.",
  tool: "Outil",
  other: "Autre outil",
  otherDetail: "Tout programme qui lit les consignes sur son entrée et travaille dans le dossier courant.",
  installedAt: (path: string) => `Installé : ${path}`,
  notInstalled: (environment: string) => `Pas trouvé sur ${environment} : installez-le, ou indiquez son chemin.`,
  name: "Nom du fournisseur",
  nameHint: "Le même nom que dans routing.toml : c'est lui qui relie les modèles à cet outil.",
  nameWrong: "Lettres, chiffres, point, tiret ou souligné, 64 caractères au plus.",
  nameTaken: "Ce nom est déjà déclaré sur cet environnement : modifiez-le depuis la liste.",
  command: "Commande de l'agent",
  commandHint: "Un argument par ligne, sans guillemets. {model} est remplacé par le modèle choisi. N'y mettez jamais de clé.",
  commandMissing: "Indiquez au moins le programme.",
  test: "Commande de test (facultatif)",
  testHint: "Un argument par ligne. Elle dit si l'outil est connecté, sans appeler de modèle. Un code de sortie 0 veut dire oui.",
  models: "Modèles de la matrice",
  modelsNote: "Le nom que l'outil donne à chaque modèle. Vide : l'identifiant de la matrice est transmis tel quel.",
  modelsNames: "Pour lire ces noms dans un terminal :",
  modelName: (id: string) => `Nom de ${id} pour l'outil`,
  modelsMissing: (count: number) =>
    `${count} modèle${count > 1 ? "s" : ""} sans nom pour l'outil : l'identifiant de la matrice lui sera transmis tel quel, et il risque de le refuser.`,
  noModel: "La matrice n'a aucun modèle de ce fournisseur : il sera déclaré, mais jamais choisi.",
  neverPrivate: "Jamais pour du code privé",
  quota: "Quota (facultatif)",
  note: "Remarque (facultatif)",
  isolated: "Autoriser aussi les modes sandbox et conteneur",
  isolatedNote:
    "Dans ces modes, l'agent ne voit ni vos programmes ni vos connexions : il lui faut son programme, une clé et les domaines à joindre. Sans cela, ils refusent ce fournisseur. En mode standard, l'outil utilise sa propre connexion et Spillway ne lui transmet aucune clé.",
  program: "Programme à y déposer",
  programHint: "Chemin complet d'un fichier, ou d'un dossier, qui marche sans le reste de l'installation. L'agent le voit sous /agent, en lecture seule.",
  programWrong: "Indiquez le chemin complet du programme sur cet environnement.",
  insideCommand: "Commande dans la sandbox ou le conteneur",
  keyVariable: "Variable qui reçoit la clé",
  keyVariableHint: "En majuscules, comme API_KEY. Vide : l'outil n'a pas besoin de clé.",
  key: "Clé",
  keyHint: (file: string) =>
    `Gardée dans ${file}, lisible par votre compte seulement. Elle n'est jamais affichée, ni mise dans une commande, un journal ou un dépôt.`,
  keyKept: "Une clé est déjà enregistrée. Laissez vide pour la garder.",
  keyMissing: "Collez la clé, ou videz le nom de la variable.",
  keyByRoot: (file: string) => `La clé ira dans ${file}. Ne la saisissez pas ici : root l'écrit sur l'environnement, l'étape suivante montre comment.`,
  domains: "Domaines à autoriser",
  domainsHint: "Un par ligne. Ils s'ajoutent à ceux de l'environnement, pour tous les agents isolés.",
  domainsNow: (domains: string[]) => `Déjà autorisés : ${domains.join(", ")}.`,
  review: "Relire",
  back: "Retour",

  runs: "Spillway lancera cette commande",
  runsWith: "Avec les droits du compte des agents. Vérifiez chaque argument.",
  runsFreely: (options: string[]) =>
    `Avec ${options.join(", ")}, l'agent lance n'importe quelle commande sans demander. En mode standard, rien ne l'isole : il agit avec tous les droits de ce compte, sur tous ses fichiers. Pour le limiter, mettez le projet en mode sandbox ou conteneur.`,
  tests: "Et celle-ci pour le test, hors sandbox",
  written: (file: string) => `Ce qui sera écrit dans ${file}`,
  otherLines: "Les autres sections et les commentaires du fichier ne changent pas.",
  keyWritten: (file: string, variable: string) =>
    `La clé saisie sera enregistrée dans ${file}, lisible par votre compte seulement. En sandbox et en conteneur, l'agent la reçoit dans la variable ${variable}. Il peut donc la lire : préférez une clé limitée et révocable.`,
  opens: (domains: string[], file: string) => `Domaines ajoutés dans ${file} : ${domains.join(", ")}.`,
  save: "Enregistrer et tester",
  saving: "Enregistrement…",
  saved: (provider: string, environment: string) => `${provider} est déclaré sur ${environment}.`,

  rootTitle: "C'est à root d'écrire ce fichier",
  rootWhy:
    "Sur un environnement distant, un fournisseur est une commande que les agents lancent : ils ne doivent pas pouvoir la changer. Spillway ne l'écrit donc pas à votre place. Dans un terminal de l'environnement, avec un compte qui a sudo :",
  rootFile: (file: string) => `Ouvrez ${file}, puis collez-y cette section, à la place de l'ancienne s'il y en a une :`,
  rootEgress: (file: string) => `Remplacez le contenu de ${file} par celui-ci, qui ajoute les domaines :`,
  rootKey: "Enregistrez la clé : collez-la après avoir lancé cette commande. Elle ne s'affiche pas et n'entre pas dans l'historique.",
  copyCommand: "la commande",
  copySection: "la section",
  copyList: "la liste des domaines",
  pasted: "C'est écrit : vérifier",
};

/** The first launch. */
export const wizardText = {
  title: "Bienvenue dans Spillway",
  about: "Trois étapes pour être prêt. Chacune peut être passée et reprise plus tard.",
  progress: "Progression",
  step: (number: number) => `Étape ${number}`,
  done: "faite",
  skipped: "passée",
  previous: "← Précédent",
  next: "Continuer",
  finish: "Terminer",
  finishWithout: "Terminer sans projet",
  steps: {
    environment: {
      short: "Environnement",
      title: "Ajoutez un environnement",
      detail:
        "Un environnement est une machine qui porte des ateliers. Ce poste est déjà là ; un serveur distant s'ajoute quand vous voulez.",
    },
    github: {
      short: "GitHub",
      title: "Liez votre compte GitHub",
      detail:
        "Le lien sert à lister et à créer des dépôts, et à ouvrir des pull requests. Le jeton reste sur ce poste.",
    },
    project: {
      short: "Projet",
      title: "Créez ou liez un premier projet",
      detail: "Un projet est un dépôt GitHub. Vous pourrez en ajouter d'autres plus tard.",
    },
  },
};
/** Detail screens, lists and creation forms: kept together. */
export const roleHelp: Record<Role, string> = {
  sensei: "Environnement principal : ce poste. Il porte l'interface, le jeton GitHub et le pilotage. Un seul, toujours local.",
  dev: "Porte des ateliers et leurs agents.",
  runner: "Exécute la file de runs déportés (vérifications, tests…), jusqu'à sa limite de runs en parallèle.",
  orchestrator: "Peut porter l'orchestrateur d'un projet (en service s'il est distant).",
};

export const detailText = {
  thresholdsLink: "Seuils",
  limitsLink: "Limites",
  workspacesAreAgents: "en cours = agents en parallèle",
  runsNow: "en cours",
  waitingRuns: (count: number) => `${count} en attente`,
  ceiling: (value: number) => `plafond ${value} (root)`,
  full: "limite atteinte",
  clients: "Clients autorisés",
  queued: (count: number) => `${count} dans la file`,
  cores: (count: number) => `${count} cœur${count > 1 ? "s" : ""}`,
  gigabytes: (used: number, total: number) => `${used} / ${total} Go`,
  thresholdOf: (value: number, own: boolean) => `seuil ${value} %${own ? "" : " (global)"}`,
  leftoverCounts: (worktrees: number, urls: number) =>
    `${worktrees} worktree${worktrees > 1 ? "s" : ""}, ${urls} URL${urls > 1 ? "s" : ""}`,
  gone: "Ce qui n'apparaîtra plus ici",
  goneWorkspaces: (count: number | null) =>
    count === null ? "Ses ateliers (nombre inconnu)" : `${count} atelier${count > 1 ? "s" : ""}`,
  goneWorktrees: (count: number | null) =>
    count === null ? "Ses worktrees (nombre inconnu)" : `${count} worktree${count > 1 ? "s" : ""}`,
  goneProjects: (count: number | null) =>
    count === null ? "Ses projets clonés (nombre inconnu)" : `${count} projet${count > 1 ? "s" : ""} cloné${count > 1 ? "s" : ""}`,
  goneTasks: (count: number) =>
    `${count} tâche${count > 1 ? "s" : ""} en cours ou en attente de son orchestrateur`,
  typeToConfirm: (name: string) => `Pour confirmer, saisissez ${name}`,
};

export const projectText = {
  identifier: "Identifiant",
  githubRepository: "Dépôt GitHub",
  visibility: "Visibilité",
  visibilityOf: (isPrivate: boolean) => (isPrivate ? "Privé" : "Public"),
  satisfied: (client: string) => `Satisfaite par le client ${client}`,
  unsatisfied: (client: string) => `Non satisfaite par le client ${client}`,
  commands: "Commandes d'atelier",
  declared: "workspace.up déclarée",
  notDeclared: "Aucune commande de démarrage déclarée",
  declaredSome: "workspace.up absente d'au moins un clone",
  orchestrator: "Orchestrateur",
  noOrchestrator: "Aucun",
  manage: "Gérer",
  manageName: "Gérer l'orchestrateur du projet",
  deploy: "Déployer sur un environnement",
  deployName: (repository: string) => `Déployer sur un environnement : ${repository}`,
  noCommandTitle: "Projet sans commande de démarrage",
  noCommandDetail:
    "La définition du projet ne déclare pas de commande workspace.up : ses ateliers sont créés sans application lancée. Déclarez workspace.up et workspace.down dans la définition du projet pour les lancer.",
};

export const addressText = {
  open: "Ouvrir l'atelier",
  copy: "Copier l'adresse",
  opens: "(s'ouvre dans le navigateur)",
};

export const workspaceText = {
  openUrl: "Ouvrir l'atelier",
  removeDone: "Supprimer l'atelier",
  openUrlName: (slug: string) => `Ouvrir l'atelier ${slug} dans le navigateur`,
  remove: "Supprimer",
  createdBy: (when: string, by: string) => `${when} par ${by}`,
  lastLines: "200 dernières lignes au plus",
};

export const taskText = {
  waitingTitle: "La tâche attend",
};

export const groupText = {
  unknown: "Ce groupe n'est pas connu.",
  projects: "Projets du groupe",
  columns: ["Projet", "Dépôt GitHub", "Cloné sur", "Ateliers"],
  caption: (group: string) => `Projets du groupe ${group}`,
  create: "Nouveau groupe",
  edit: "Modifier",
  editName: (group: string) => `Modifier le groupe ${group}`,
  submitNew: "Créer le groupe",
  submit: "Enregistrer",
  lead: "Un seul niveau : un groupe contient des projets, jamais d'autres groupes. Son dossier est créé sur chaque environnement dev.",
  name: "Nom",
  namePlaceholder: "ex. boutique",
  nameHint: "Lettres minuscules, chiffres et tirets.",
  nameTaken: "Un groupe ou un projet porte déjà ce nom.",
  nameFixed: (group: string) => `Nom : ${group}. Le renommer déplacerait les dossiers des projets sur chaque environnement : à faire hors de l'interface.`,
  description: "Description",
  descriptionHint: "Une ligne, 500 caractères au plus.",
  contextField: "Dépôt de contexte partagé (facultatif)",
  contextPlaceholder: "propriétaire/depot",
  contextHint: "Sur GitHub. Cloné dans <groupe>/context/ et monté en lecture seule dans les ateliers du groupe.",
  contextFormat: "Format attendu : propriétaire/dépôt.",
  saving: "Enregistrement sur les environnements…",
  saved: (group: string) => `Groupe ${group} enregistré.`,
  refused: "Certains environnements n'ont pas enregistré le groupe.",
  /** What a code means for a group, when it says more than `failureText`. */
  reasons: {
    unreachable: "ne répond pas",
    unknown_command: "sa version de Spillway ne connaît pas les groupes : mettez-le à jour",
    repo_in_use: "des ateliers du groupe peuvent utiliser l'ancien contexte : supprimez-les d'abord",
    incompatible_contract: "version incompatible : mettez-le à jour",
    worktree_dirty: "l'ancien contexte contient du travail absent du dépôt",
  } as Record<string, string>,
  removeKeys: "Clés de déploiement à supprimer sur le dépôt de l'ancien contexte :",
  openGroup: "Voir le groupe",
  context: "Contexte partagé",
  optional: "(facultatif)",
  repository: "Dépôt",
  place: "Emplacement",
  inWorkspaces: "Dans les ateliers",
  readOnly: "Monté en lecture seule",
  content: "Contenu",
  contentDetail: "Décisions communes, contrats entre dépôts (API, schémas), surcouche d'agents commune au groupe",
  reviewed: "Versionné : chaque changement passe par une revue dans ce dépôt.",
  mounted: "La commande de démarrage d'un projet le monte depuis SPILLWAY_GROUP_CONTEXT.",
  noContext: "Aucun dépôt de contexte partagé. Facultatif : un dépôt Git cloné dans le dossier du groupe et monté en lecture seule dans les ateliers de ses projets.",
  places: "Sur les environnements",
  placesCaption: (group: string) => `Le groupe ${group} sur chaque environnement`,
  placeColumns: ["Environnement", "Groupe", "Contexte partagé"],
  placeState: { same: "À jour", different: "Différent", missing: "Absent", outdated: "Version trop ancienne", unknown: "Inconnu" },
  placeDetail: {
    same: "",
    different: "",
    missing: "Enregistrez à nouveau le groupe pour l'y appliquer.",
    outdated: "Mettez Spillway à jour sur cet environnement.",
    unknown: "L'état du groupe n'a pas pu être lu sur cet environnement.",
  },
  differ: "Différent selon les environnements",
  differLead: "Les environnements ne disent pas la même chose de ce groupe. Rien n'est synchronisé tant que vous n'avez pas choisi la bonne version. Si vous n'êtes pas à l'origine de cet écart, vérifiez qui a changé le fichier du groupe.",
  choose: "Choisir la bonne version",
  chooseLegend: "Version à garder sur tous les environnements",
  chooseFirst: "Choisissez d'abord une version.",
  noDescription: "Sans description",
  withoutContext: "sans contexte partagé",
  heldBy: (environments: string[]) => `Sur ${environments.join(", ")}`,
  chooseBefore: "Choisissez d'abord la bonne version du groupe.",
  notCloned: "Pas encore cloné",
  cloned: (commit: string | null) => (commit ? `Cloné, commit ${commit.slice(0, 7)}` : "Cloné, dépôt vide"),
  fetched: (when: string) => `récupéré le ${when}`,
  clone: "Cloner",
  cloneName: (environment: string) => `Cloner le contexte sur ${environment}`,
  update: "Mettre à jour",
  updateName: (environment: string) => `Mettre à jour le contexte sur ${environment}`,
  syncing: "Lecture du dépôt…",
  synced: (environment: string) => `Contexte à jour sur ${environment}.`,
  addKey: "Ajoutez cette clé de déploiement au dépôt, sans le droit d'écriture, puis continuez.",
  keyPage: "Page GitHub",
  keyTitle: "Titre",
  publicKey: "Clé publique",
  keyFingerprint: "Empreinte",
  keyRefused: "Le dépôt n'accepte pas encore cette clé.",
  keyAdded: "Clé ajoutée, cloner",
};

/** In the place of a list with nothing to show: what is missing, and what it is for. */
export const emptyText = {
  environments: { title: "Aucun environnement", why: "Un environnement est une machine qui fait tourner des projets et leurs ateliers : ce poste ou un serveur joint par SSH." },
  runners: { title: "Aucun runner", why: "Ajoutez un environnement avec le rôle Runner pour déporter les runs des environnements dev." },
  repositories: { title: "Aucun répertoire sur cet environnement", why: "Déployez un projet depuis l'écran Projets pour le cloner ici." },
  runs: { title: "Aucun run", why: "Les runs que les ateliers confient à ce runner apparaîtront ici." },
  workspaces: { title: "Aucun atelier", why: "Un atelier regroupe le worktree d'une branche, son application lancée et son URL. Une tâche crée le sien." },
  groups: { title: "Aucun groupe", why: "Un groupe réunit plusieurs dépôts d'un même produit, par exemple un front, un back et une bibliothèque, avec un contexte commun." },
  members: { title: "Aucun projet", why: "Ce groupe ne contient encore aucun projet." },
  projects: { title: "Aucun projet", why: "Créez un dépôt depuis zéro, ou liez un dépôt GitHub existant. Spillway ajoute le dossier .spillway/ de départ puis le clone sur l'environnement choisi." },
  clones: { title: "Aucun clone", why: "Aucun environnement lu ne porte de clone de ce projet." },
  tasks: { title: "Aucune tâche", why: "Une tâche confie un travail à un agent sur une branche. Créez-en une, ou liez-la à une carte Trello." },
  orchestrated: { title: "Aucun projet confié à un orchestrateur", why: "Démarrez un orchestrateur, puis confiez-lui un projet depuis la page de ce projet." },
  processes: { title: "Aucun processus", why: "Aucun orchestrateur ne tourne. Celui de ce poste se démarre ci-dessus." },
  rules: { title: "Aucune règle", why: "Les règles sont définies dans le dossier .spillway/ de chaque projet. Créez ou liez un projet pour en voir." },
  journal: { title: "Aucun événement", why: "Le journal se remplit dès qu'un environnement, un atelier ou une tâche entre en jeu." },
  activity: { title: "Aucun événement", why: "Ce que font les agents et les orchestrateurs apparaîtra ici." },
  notifications: { title: "Aucune notification", why: "Les alertes de seuil, les échecs et les fins de tâche apparaîtront ici." },
};

export const listText = {
  revokedOn: (environments: string) => `Clé révoquée sur ${environments}`,
  createProject: "Créer un projet",
  linkRepository: "Lier un dépôt existant",
};

export const runnerText = {
  queue: "Voir la file",
  queueName: (runner: string) => `Voir la file de ${runner}`,
  runningRun: (task: string, project: string) => `${task} · ${project}`,
  closing: "La file complète de chaque runner est dans l'onglet File de sa fiche.",
};

export const orchestratorText = {
  place: "Où tourne l'orchestrateur de ce projet",
  placeName: (project: string) => `Où tourne l'orchestrateur de ${project}`,
  moveTo: (place: string, project: string) => `${place} : déplacer ${project}`,
  startOn: (place: string, project: string) => `${place} : relancer ${project}`,
  stopped: "Arrêté",
  stopName: (project: string) => `Arrêté : arrêter l'orchestrateur de ${project}`,
  notDistributed: "Aucun orchestrateur actif : les tâches de ce projet ne sont pas distribuées.",
  silent: "Son orchestrateur ne répond pas ou ne tourne pas : rien ne peut être changé.",
  switchTitle: (project: string, place: string) => `Orchestrateur de ${project} : passer à « ${place} »`,
  switched: (project: string, place: string) => `Orchestrateur de ${project} : ${place.charAt(0).toLowerCase()}${place.slice(1)}.`,
  switch: "Basculer",
  stop: "Arrêter l'orchestrateur",
  moveDetail: "Celui qui est actif aujourd'hui s'arrête : les deux ne tournent jamais en même temps pour un même projet. Une tâche de niveau 5 devra être validée de nouveau.",
  startDetail: "Les tâches en attente sont de nouveau distribuées et les règles activées se déclenchent de nouveau.",
  stopDetail: "Les tâches en attente ne seront plus distribuées et les règles activées de ce projet ne pourront plus se déclencher. Les autres projets continuent.",
  onWorkstation: "Il ne travaille que tant que le poste est allumé.",
  asService: "Il continue à travailler poste éteint, avec les clés de déploiement de l'environnement, jamais avec votre accès GitHub.",
  atWork: (count: number) => `${count} tâche${count > 1 ? "s" : ""} en cours`,
  agreeMove: "Arrêter ces tâches avant la bascule. Elles repassent « en attente » et reprendront sous le nouvel orchestrateur.",
  agreeStop: "Arrêter ces tâches. Elles repassent « en attente » et reprendront quand l'orchestrateur sera relancé.",
  one: "Un seul orchestrateur peut être actif par projet : en passer un en marche arrête l'autre. Le choix de l'environnement d'exécution de chaque tâche est indépendant.",
};

/** The orchestrator of this workstation. */
export const ownOrchestratorText = {
  title: "Orchestrateur de ce poste",
  about: "Il distribue les tâches aux agents. Il tourne tant que Spillway est ouvert, fenêtre réduite comprise, et s'arrête quand vous quittez Spillway.",
  stay: "Restez près de ce poste pendant qu'il travaille. Il n'est pas relancé tout seul à la prochaine ouverture.",
  first: "Au premier démarrage, Spillway télécharge son programme s'il manque.",
  elsewhere: "Il a été démarré hors de Spillway (terminal ou service) : arrêtez-le là où vous l'avez lancé.",
  absent: "Spillway n'est pas installé sur ce poste : utilisez l'orchestrateur d'un environnement distant.",
  silent: "Ce poste ne répond pas.",
  since: (at: string) => `Démarré le ${at}.`,
  start: "Démarrer",
  startName: "Démarrer l'orchestrateur de ce poste",
  started: "L'orchestrateur de ce poste est démarré.",
  stop: "Arrêter",
  stopName: "Arrêter l'orchestrateur de ce poste",
  stopped: "L'orchestrateur de ce poste est arrêté.",
  stopTitle: "Arrêter l'orchestrateur de ce poste ?",
  stopDetail: "Aucune tâche ne sera distribuée et aucune règle ne se déclenchera jusqu'au prochain démarrage. Les agents déjà lancés finissent leur session : leur travail est repris au prochain démarrage.",
  atWork: "Tâches en cours",
};

/** Quitting while agents work on this workstation. */
export const quitText = {
  title: (tasks: number) => (tasks > 1 ? "Des agents travaillent encore sur ce poste" : "Un agent travaille encore sur ce poste"),
  detail: (tasks: number) =>
    tasks > 1
      ? "Si vous quittez Spillway maintenant, personne ne les surveille plus. Laissez-les finir, ou arrêtez-les avant de quitter."
      : "Si vous quittez Spillway maintenant, personne ne le surveille plus. Laissez-le finir, ou arrêtez-le avant de quitter.",
  heading: (tasks: number) => (tasks > 1 ? "Tâches en cours" : "Tâche en cours"),
  finish: "Laisser finir",
  finishDetail: "« Laisser finir » garde Spillway ouvert : quittez-le une fois le travail fini.",
  stop: "Arrêter et quitter",
  stopDetail: "Une tâche arrêtée reprend au prochain démarrage de l'orchestrateur, avec une nouvelle tentative.",
  stopping: "Arrêt en cours…",
  anyway: "Quitter quand même",
};

/** What a project needs before one of its tasks can start. */
export const readyText = {
  title: "Avant de lancer une tâche",
  lead: (project: string) => `Ce qu'il faut pour que les agents travaillent sur ${project}.`,
  state: { done: "Prêt", todo: "À faire", unknown: "Inconnu", note: "À savoir" },
  orchestrator: {
    name: "Un orchestrateur en marche",
    local: "Celui de ce poste. Il tourne tant que Spillway est ouvert.",
    remote: (environment: string) => `Celui de ${environment}, choisi dans la configuration.`,
    see: "Voir l'environnement",
  },
  assigned: {
    name: "Le projet confié à l'orchestrateur",
    about: "Rien ne démarre pour autant : une tâche se crée à la main et les règles restent inactives.",
    stopped: "Ce projet a été arrêté dans son orchestrateur.",
    noRepository: "Impossible d'ici : aucun clone de ce projet sur un environnement qui répond n'a de dépôt GitHub.",
    give: "Confier",
    giveName: (project: string) => `Confier ${project} à l'orchestrateur`,
    given: "Le projet est confié à l'orchestrateur.",
    startFirst: "Démarrez d'abord l'orchestrateur.",
    see: "Voir les projets de l'orchestrateur",
  },
  matrix: {
    name: "Une matrice de modèles",
    about: "Le fichier routing.toml dit quels modèles servent à chaque niveau.",
    remote: "L'orchestrateur distant applique sa copie, que ce poste ne lit pas.",
    see: "Écrire la matrice",
  },
  provider: {
    name: "Un fournisseur de modèles configuré",
    about: "Sur un environnement où le projet est cloné.",
    unknown: "Il se lit une fois le projet confié à un orchestrateur en marche.",
    see: "Voir les fournisseurs",
  },
  agents: {
    name: "Les agents autorisés sur un environnement",
    about: "En mode Standard, le dépôt doit être déclaré fiable. En mode Sandbox ou Conteneur, rien à faire.",
    seeMode: "Changer le mode des agents",
  },
  runner: {
    name: "De quoi lancer les tests",
    about: "Aucun runner n'est rattaché aux environnements de ce projet. S'il déclare des tests, ses tâches attendront avant la relecture.",
    here: "Sans runner, ce poste lance les tests du projet dans un conteneur, un run à la fois. Il faut une image déclarée par le projet (runs.image) et déjà présente sur ce poste.",
    see: "Voir les runners",
  },
  noProject: { title: "Aucun projet", why: "Une tâche porte sur un projet : créez-en un ou liez un dépôt existant." },
  unlisted: "Un projet manque dans la liste ? Aucun orchestrateur en marche ne le gère.",
  toProjects: "Ouvrir sa page pour le lui confier",
  isolate: (level: number) =>
    `Au niveau ${level}, cette tâche sera refusée : la machine est partagée et ce projet est en mode Standard, même fiable. Passez-le en Sandbox ou en Conteneur.`,
  isolateFrom: (level: number) => `Aucun modèle d'un niveau inférieur n'a de fournisseur configuré : la tâche montera au niveau ${level}.`,
};

export const notificationText = {
  open: "Ouvrir",
  openAbout: (title: string) => `Ouvrir : ${title}`,
  markRead: "Marquer lue",
  markReadAbout: (title: string) => `Marquer lue : ${title}`,
  markUnread: "Marquer non lue",
  markUnreadAbout: (title: string) => `Marquer non lue : ${title}`,
  unread: "Non lue. ",
  stillOpen: "toujours à traiter",
};

export const deployText = {
  title: (repository: string, environment: string) => `Déploiement de ${repository} sur ${environment}`,
  about: "Une étape en échec se relance seule : les étapes terminées sont gardées.",
  unknown: "Ce déploiement n'est pas dans la liste : il est terminé et oublié, ou abandonné.",
  count: (done: number, total: number) => `${done} étape${done > 1 ? "s" : ""} sur ${total}`,
  progress: "Progression du déploiement",
  over: "Terminé",
  stopped: "Interrompu",
  waiting: "En attente de la clé",
  running: (step: string) => `En cours : ${step}…`,
  notes: "Détail des étapes",
  step: {
    repository: { name: "Dépôt GitHub", about: "Créer le dépôt, ou le lier s'il existe." },
    adopt: { name: "Dossier .spillway/", about: "Ajouter le dossier de départ s'il manque : configuration et version de Spillway." },
    key: {
      name: "Clé de déploiement",
      about: "Spillway génère la clé sur l'environnement. Vous l'ajoutez au dépôt sur GitHub.",
    },
    clone: { name: "Clonage sur l'environnement", about: "Cloner le dépôt avec cette clé, puis tester l'écriture." },
    workspace: { name: "Premier atelier", about: "Démarrer un premier atelier. Cela peut durer plusieurs minutes." },
  },
  state: { pending: "En attente", running: "En cours", done: "Terminée", failed: "Échec", key: "À vous" },
  handTitle: "Il manque une action de votre part.",
  handDetail: (environment: string, repository: string) =>
    `Ajoutez la clé de déploiement de ${environment} au dépôt ${repository}. Le déploiement reprend tout seul ensuite.`,
  addKey: "Ajouter la clé",
  failedAt: (step: string) => `Échec à l'étape « ${step} ».`,
  retry: (number: number) => `Réessayer l'étape ${number}`,
  abandon: "Abandonner le déploiement",
  kept: "Les étapes déjà terminées sont conservées.",
  doneTitle: "Déploiement terminé.",
  doneDetail: (repository: string, environment: string, started: boolean) =>
    `${repository} est cloné sur ${environment}${started ? " et son premier atelier tourne" : ""}.`,
  noWorkspace: "Aucun atelier n'est démarré.",
  undecided: (fields: string[]) =>
    `Il reste à décider dans la définition du projet : ${fields.join(", ")}. Une fois la définition complétée et fusionnée, choisissez « Déployer sur un environnement » sur la page du projet : le premier atelier démarre.`,
  assigned: ({ orchestrator, already }: Assigned) => {
    if (orchestrator === null) return "";
    const where = orchestrator === "local" ? "de ce poste" : `de ${orchestrator}`;
    return already
      ? `L'orchestrateur ${where} gère déjà un projet de ce nom : rien n'y change.`
      : `L'orchestrateur ${where} gère ce projet.`;
  },
  notAssigned: "Aucun orchestrateur ne gère encore ce projet.",
  assignAgain: "Confier à nouveau à l'orchestrateur",
  startAndAssign: "Démarrer l'orchestrateur et lui confier le projet",
  startDetail: "Celui de ce poste tourne tant que Spillway est ouvert.",
  seeProjects: "Voir les projets",
  guide: "Ajouter un projet",
  keyTitle: "Ajoutez la clé de déploiement",
  keySay: (environment: string) =>
    `Elle permet à l'environnement ${environment} de lire et d'écrire dans ce dépôt, et dans aucun autre.`,
  keyName: "Titre",
  keyValue: "Clé",
  keyTodo: ["Collez la clé dans **Key**.", "Cochez **Allow write access**, puis **Add key**."],
  keyDeleteOld: (fingerprint: string) => `Supprimez d'abord l'ancienne clé, d'empreinte ${fingerprint}.`,
  keyAction: "Copier la clé et ouvrir GitHub",
  keyCaption: "Settings, puis Deploy keys.",
  keyWaiting: (environment: string) => `Test de la clé depuis ${environment}…`,
  keyNotCopied: "La clé n'a pas pu être copiée : copiez-la avec son bouton. Test de la clé en cours…",
  keyActive: (environment: string) => `GitHub accepte la clé de ${environment}.`,
  keyReadOnly:
    "La clé est ajoutée, mais en lecture seule. Supprimez-la sur GitHub, puis ajoutez-la avec « Allow write access ».",
  keyNotFound: (repository: string) =>
    `GitHub ne reconnaît pas cette clé. Vérifiez que vous l'avez bien ajoutée à ${repository}, et pas à un autre dépôt.`,
};

export const formText = {
  taskLead: "Une tâche confie un travail à un agent, sur une branche et un atelier dédiés.",
  environmentLead: "Un environnement porte des ateliers : ce poste, ou un serveur distant joint en SSH.",
  titlePlaceholder: "Ex. : Validation du formulaire d'inscription",
  instructionsPlaceholder: "Décrivez le résultat attendu, les contraintes, les tests à écrire.",
  environmentHint: "Indépendant de l'endroit où tourne l'orchestrateur.",
  card: "Carte Trello (facultatif)",
  cardPlaceholder: "https://trello.com/c/…",
  cardHint: "Lie la tâche à sa carte : le lien apparaît dans la file.",
  cardList: "Liste de la carte",
  cardInvalid: "Adresse de carte Trello attendue : https://trello.com/c/…",
  kind: "Type d'environnement",
  localChoice: "Ce poste (local)",
  localExists: "L'environnement local existe déjà.",
  sshChoice: "Serveur distant (SSH)",
  sshAbout: "Ateliers en HTTPS sur un domaine.",
  name: "Nom de l'environnement",
  nameHint: "Lettres minuscules, chiffres et tirets.",
  badName: "Saisissez un nom fait de lettres minuscules, de chiffres et de tirets, qui ne commence pas par un tiret.",
  localName: "« local » désigne déjà ce poste. Choisissez un autre nom.",
  address: "Adresse SSH",
  addressHint:
    "Un alias de ~/.ssh/config, un serveur, ou utilisateur@serveur. L'authentification se fait par clé, jamais par mot de passe ; un port ou une clé se règlent dans ~/.ssh/config.",
  badAddress:
    "Saisissez un alias, un serveur ou utilisateur@serveur : lettres, chiffres, points, tirets et « _ », sans espace, sans port et sans tiret au début.",
  roles: "Rôles",
  rolesHint: "Ils remplacent ceux que la machine porte déjà.",
  senseiOnlyLocal: "Réservé au poste local : un seul environnement principal.",
  noRole: "Choisissez au moins un rôle.",
  confirmTitle: "Est-ce la bonne machine ?",
  target: "Cible réelle",
  targetValue: (user: string, server: string, port: string) => `${user}@${server}, port ${port}`,
  back: "Retour",
  rolesBlocked: "Les rôles ne seront pas demandés : la machine refuse toute action tant que sa version est incompatible.",
  rolesRequested: (name: string) => `Rôles demandés à ${name}.`,
  rolesFailedTitle: (name: string) => `${name} est ajouté, mais ses rôles n'ont pas pu être demandés`,
  retryRoles: "Redemander les rôles",
  openEnvironment: "Ouvrir l'environnement",
};

/** The agents of the catalogue (`specs/spec-agent-catalogue.md`): name and mission. */
export const agentText: Record<string, { name: string; mission: string }> = {
  "dev-back": { name: "Développeur back", mission: "Écrit le code hors de l'interface." },
  "dev-front": { name: "Développeur front", mission: "Écrit le code de l'interface." },
  fixer: { name: "Correcteur", mission: "Corrige un run en échec ou une revue refusée." },
  "lead-architect": { name: "Architecte", mission: "Fait les choix de conception et les contrats entre les parties." },
  "project-lead": { name: "Chef de projet", mission: "Découpe le travail en tâches et rédige les consignes." },
  "qa-back": { name: "Testeur back", mission: "Écrit les tests unitaires et d'intégration hors de l'interface." },
  "qa-front": { name: "Testeur front", mission: "Écrit les tests de l'interface, bout en bout compris." },
  "review-accessibility": { name: "Relecteur accessibilité", mission: "Relit l'accessibilité de l'interface." },
  "review-code": { name: "Relecteur de code", mission: "Relit les changements d'une tâche." },
  "review-pr": { name: "Relecteur de pull request", mission: "Relit une pull request dans son ensemble." },
  "review-release": { name: "Relecteur de version", mission: "Fait la dernière relecture avant une version." },
  "review-security": { name: "Relecteur sécurité", mission: "Cherche les risques de sécurité." },
};
export const agentName = (key: string): string => agentText[key]?.name ?? key;

/** Why the catalogue has an agent active or not, by its stable sentence. */
export const agentReason: Record<string, string> = {
  always: "Actif dans tout projet",
  "surfaces unknown": "Le projet ne déclare pas ses surfaces",
  "surfaces includes ui": "Le projet a une interface",
  "surfaces has no ui": "Le projet n'a pas d'interface",
  "surfaces includes service, library or cli": "Le projet a un service, une bibliothèque ou une ligne de commande",
  "surfaces has no service, library or cli": "Le projet n'a ni service, ni bibliothèque, ni ligne de commande",
  "no test convention active": "Aucune convention de test active",
  "project.remote is declared": "Le projet déclare son dépôt distant",
  "project.remote is not declared": "Le projet ne déclare pas de dépôt distant",
  "override: enabled": "Activé par la définition du projet",
  "override: disabled": "Désactivé par la définition du projet",
  "no definition": "Projet sans définition : rien n'est désactivé",
};

/** By what they do, for whoever chooses them. */
export const agentGroups = [
  { name: "Préparer", agents: ["project-lead", "lead-architect"] },
  { name: "Développer", agents: ["dev-back", "dev-front", "fixer"] },
  { name: "Tester", agents: ["qa-back", "qa-front"] },
  { name: "Relire", agents: ["review-code", "review-security", "review-accessibility", "review-pr", "review-release"] },
];

export const agentPickerText = {
  title: (project: string) => `Agents actifs de ${project}`,
  lead: "Décochez un agent pour le désactiver. Spillway ouvre une pull request sur GitHub : le choix s'applique quand vous la fusionnez.",
  automatic: (why: string) => `Choix de Spillway : ${why.charAt(0).toLowerCase()}${why.slice(1)}.`,
  own: (active: boolean) => `Choix du projet. Spillway l'aurait ${active ? "activé" : "désactivé"}.`,
  lost: {
    "project-lead": "Plus aucun agent ne découpera le travail ni ne rédigera les consignes : vous écrirez chaque tâche.",
    "qa-back": "Plus aucun agent dédié n'écrira les tests hors de l'interface.",
    "qa-front": "Plus aucun agent dédié n'écrira les tests de l'interface, bout en bout compris.",
    "review-code": "Les tâches arriveront à la publication sans relecture de code. Le contrôle exigé sur GitHub ne change pas : il vient de la CI du projet.",
    "review-security": "Les tâches arriveront à la publication sans relecture de sécurité. Le contrôle exigé sur GitHub ne change pas : il vient de la CI du projet.",
  } as Record<string, string>,
  rules: (titles: string[]) =>
    titles.length === 1 ? `Cette règle active ne démarrera plus : ${titles[0]}.` : `Ces règles actives ne démarreront plus : ${titles.join(", ")}.`,
  unreviewedTitle: "Aucun agent ne relira plus le travail des autres.",
  unreviewed: "Vous serez la seule relecture avant la publication d'une tâche.",
  off: "Désactivés :",
  offDetail: "Une tâche déjà confiée à un agent désactivé échoue avec la raison : elle n'est jamais donnée à un autre.",
  on: "Activés :",
  same: "Aucun changement pour l'instant.",
  reset: "Revenir au choix de Spillway",
  submit: "Ouvrir la pull request",
  done: (number: number) => `Pull request n° ${number} ouverte : fusionnez-la pour changer les agents.`,
  unchanged: "La branche par défaut a déjà ces agents : aucune pull request n'est nécessaire.",
};

export const agentOverlayText = {
  title: (agent: string) => `Personnaliser : ${agent}`,
  lead: "Vos consignes s'ajoutent au texte de Spillway, qui n'est jamais modifié. Elles sont relues dans une pull request, puis données à l'agent au début de chaque nouvelle session.",
  inactive: "Cet agent est désactivé : vos consignes ne serviront qu'une fois l'agent activé.",
  own: "Consignes du projet",
  placeholder: "Par exemple : cherche un composant existant avant d'en écrire un.",
  hint: "En texte ou en Markdown, 32 Ko au plus. N'y mettez aucun secret : ce texte part dans le dépôt.",
  tooLarge: "Ces consignes dépassent 32 Ko : raccourcissez-les.",
  given: "Texte de Spillway (non modifiable)",
  givenHelp: "Il change seulement quand vous mettez Spillway à jour dans le projet. Vos consignes ne peuvent pas lever ses limites.",
  restore: "Revenir au texte d'origine",
  removes: "Vos consignes seront supprimées : l'agent suivra seulement le texte de Spillway.",
  same: "Aucun changement pour l'instant.",
  adds: "L'agent suivra le texte de Spillway, puis vos consignes.",
  submit: "Ouvrir la pull request",
  done: (number: number) => `Pull request n° ${number} ouverte : fusionnez-la pour changer les consignes.`,
  unchanged: "La branche par défaut a déjà ces consignes : aucune pull request n'est nécessaire.",
  elsewhere: "Le projet range ces consignes dans un autre fichier : modifiez-le à la main.",
  notGiven: "La branche par défaut n'a pas ce fichier : lancez spillway-project sync dans le projet.",
};

export const agentsText = {
  title: "Agents",
  lead: "Spillway choisit les agents d'après la définition du projet. Vous pouvez en désactiver et leur ajouter vos consignes : chaque changement passe par une pull request.",
  choose: "Choisir les agents actifs",
  customise: "Personnaliser",
  customiseName: (agent: string) => `Personnaliser : ${agent}`,
  customised: "Personnalisé",
  noGithub: "Ce projet n'a pas de dépôt sur GitHub : changez les agents dans les fichiers, à la main.",
  reading: "Lecture des réglages sur GitHub…",
  unread: "Les agents ne peuvent pas être changés tant que GitHub n'est pas lu.",
  waiting: "Un choix d'agents attend sa revue : fusionnez ou fermez sa pull request avant d'en demander un autre.",
  pending: (number: number) => `Pull request n° ${number} en attente de revue`,
  pendingChoice: "Choix des agents actifs.",
  pendingText: (agent: string) => `Consignes : ${agent}.`,
  pendingRow: (number: number) => `En attente de revue, pull request n° ${number}`,
  againName: "Vérifier à nouveau les pull requests des agents",
  undefined: "Ce projet n'a pas de définition : aucun agent n'est désactivé.",
  caption: (project: string) => `Agents de ${project}`,
  columns: ["Agent", "Mission", "État", "Pourquoi", "Règles", "Consignes"],
  active: "Actif",
  inactive: "Désactivé",
  file: (key: string, former: boolean) => (former ? `.claude/agents/spillway-${key}.md` : `.spillway/agents/${key}.md`),
  former: "Les définitions des agents de ce projet sont encore dans .claude/agents. La prochaine mise à jour de Spillway dans ce projet (spillway-project upgrade) les passe dans .spillway/agents.",
  noClone: "Agents inconnus : aucun clone joignable pour lire la définition du projet.",
  failed: "Agents inconnus : la définition du projet n'a pas pu être lue.",
};

const dayName: Record<Day, string> = {
  mon: "lundi",
  tue: "mardi",
  wed: "mercredi",
  thu: "jeudi",
  fri: "vendredi",
  sat: "samedi",
  sun: "dimanche",
};

export function ruleTrigger(trigger: RuleTrigger): string {
  switch (trigger.event) {
    case "push":
      if (trigger.branches.length === 0) return "Push sur la branche par défaut";
      if (trigger.branches.includes("*")) return "Push sur n'importe quelle branche";
      return `Push sur ${trigger.branches.join(", ")}`;
    case "pull-request":
      return "Pull request ouverte";
    case "schedule": {
      const days = trigger.days.map((d) => dayName[d]).join(", ");
      return `${days ? `Chaque ${days}` : "Tous les jours"} à ${trigger.at} (${trigger.timezone})`;
    }
  }
}

export const ruleEvent = (event: RulePass["event"]): string => {
  switch (event.kind) {
    case "push":
      return `Push sur ${event.branch}`;
    case "pull-request":
      return `Pull request ${event.number}`;
    case "schedule":
      return "Heure prévue";
  }
};

export const passResult: Record<NonNullable<RulePass["result"]>, string> = {
  done: "Succès",
  failed: "Échec",
  skipped: "Non lancée",
};
export const passState = { queued: "En attente", running: "En cours" };

/** Why a pass ended so, by the stable word of the orchestrator (`specs/spec-rules.md`). */
export const passReason: Record<string, string> = {
  to_publish: "Travail prêt, à publier",
  agent_inactive: "Agent désactivé dans le projet",
  rule_gone: "Règle retirée du projet",
  disabled: "Règle désactivée avant son départ",
  fork: "Pull request d'un fork",
  missed: "Heure manquée : l'orchestrateur ne tournait pas",
  no_commit: "Branche par défaut introuvable",
  too_many: "Trop de passages en attente",
  task_failed: "Tâche en échec",
  task_gone: "Tâche introuvable",
  unknown_level: "Niveau inconnu de la matrice",
  environment: "L'environnement ne peut plus la porter",
  not_approved: "Commande à approuver sur l'environnement",
  refused: "Refusée par l'environnement",
  exit_status: "La commande a échoué",
  runner_unreachable: "Runner injoignable",
  timeout: "Délai dépassé",
  cancelled: "Annulée",
  unreachable: "Environnement injoignable",
  error: "Erreur",
};

/** The commands the operator approves, and their key. */
export const approvalText = {
  screen: "Commandes à approuver",
  about:
    "Votre accord couvre la commande et le contenu des fichiers qu'elle lit. Si l'un d'eux change, elle ne se lance plus avant une nouvelle relecture.",
  reading: "Lecture des commandes et de leurs fichiers…",
  unread: "Les commandes à approuver n'ont pas pu être lues.",
  missingTitle: "Liste incomplète",
  missing: (names: string) => `Sans réponse, ou trop ancien pour les approbations : ${names}.`,
  skippedTitle: "Commandes impossibles à relire",
  none: "Rien à approuver",
  noneDetail: "Toutes les commandes de vos ateliers ont votre accord.",
  localTitle: "Sur ce poste, un accord n'arrête pas un agent",
  localDetail:
    "Vous et les agents locaux partagez un compte : l'un d'eux pourrait approuver à votre place. N'y laissez pas l'orchestrateur tourner sans surveillance. Sur un environnement distant, seul le compte opérateur approuve.",
  noneAnswered: "Les environnements qui ont répondu n'attendent aucun accord.",
  all: (count: number) => (count > 1 ? `Approuver les ${count} commandes…` : "Approuver la commande…"),
  alone: "Approuver seule",
  aloneName: (command: string, project: string, environment: string) =>
    `Approuver seule ${command} de ${project} sur ${environment}`,
  workspaces: (count: number) => (count > 1 ? "Ateliers" : "Atelier"),
  clone: "Aucun : déclarée par le dépôt cloné",
  on: (environment: string) => `sur ${environment}`,
  command: "Commande",
  before: "Avant :",
  files: "Fichiers couverts",
  noFile: "Aucun fichier du dépôt",
  state: {
    unknown: "Jamais approuvé depuis ce poste",
    added: "Nouveau",
    changed: "Modifié",
    same: "inchangé",
    removed: "N'est plus couvert",
  },
  absent: "(absent)",
  changes: (path: string) => `Ce qui a changé dans ${path}`,
  content: (path: string) => `Contenu de ${path}`,
  omittedTitle: "Contenu non affiché",
  omitted: {
    binary: "Ce fichier n'est pas du texte. Relisez-le dans l'atelier et comparez son empreinte avant d'approuver.",
    large: "Ce fichier est trop long pour être affiché ici. Relisez-le dans l'atelier et comparez son empreinte avant d'approuver.",
  },
  line: { added: "Ajouté : ", removed: "Retiré : " },
  skippedLines: (count: number) => `… ${count} ligne${count > 1 ? "s" : ""} inchangée${count > 1 ? "s" : ""} …`,
  onlyCommand: "Seule la commande a changé.",
  nothingToRead: "Aucun contenu à relire : seule la commande est à approuver.",
  title: (count: number) => (count > 1 ? `Approuver ${count} commandes ?` : "Approuver cette commande ?"),
  lead: "Vous approuvez exactement ce qui est affiché. Si un fichier change entre-temps, rien n'est approuvé.",
  approve: "Approuver",
  where: (project: string, environment: string) => `${project} sur ${environment}`,
  passphrase: "Phrase secrète de la clé opérateur",
  passphraseMissing: "Saisissez la phrase secrète de la clé opérateur.",
  help: (count: number) =>
    `Demandée une fois pour ${count > 1 ? `ces ${count} commandes` : "cette commande"}, puis oubliée.`,
  helpRule: "Demandée pour cette activation, puis oubliée. Désactiver une règle ne la demande jamais.",
  agentTitle: "Clé prise dans ssh-agent.",
  agentDetail:
    "Aucune phrase secrète à saisir. Si la clé a été chargée avec ssh-add -c, votre système vous demande de confirmer.",
  sending: "Envoi en cours…",
  done: (count: number) => (count > 1 ? `${count} commandes approuvées.` : "Commande approuvée."),
  failedTitle: "Certaines commandes n'ont pas été approuvées",
  waitingTitle: (commands: string) => `Commande à approuver : ${commands}`,
  waitingDetail: "Elle ne sera pas lancée tant que vous ne l'avez pas relue.",
  review: "Relire et approuver",
  reviewFirst: "Relire et approuver d'abord",
  downTitle: "Le script de nettoyage ne sera pas lancé",
  downDetail:
    "workspace.down n'a pas votre accord dans sa version actuelle. Spillway supprime lui-même les conteneurs, les volumes et l'URL. Ce que le script aurait nettoyé ailleurs peut rester.",
  ruleTitle: (rule: string, environment: string) => `Activer « ${rule} » sur ${environment} ?`,
  ruleLead: "Sur un environnement distant, seul le compte opérateur active une règle : elle lancera du travail sans vous.",
  ruleEnable: "Activer",
  levelTitle: (title: string, level: number) => `Valider le niveau ${level} pour « ${title} » ?`,
  levelLead: (repository: string) =>
    `Sur un environnement distant, seul le compte opérateur valide un niveau. Votre accord vaut pour cette tâche seulement, dans le dépôt ${repository}.`,
  levelApprove: "Valider",
  helpLevel: "Demandée pour cette validation, puis oubliée.",
  settingsAbout:
    "Approuver une commande, activer une règle ou valider un niveau à distance utilise votre clé opérateur, distincte du compte des agents.",
  agent: "Utiliser ssh-agent",
  agentOn: "La clé chargée avec ssh-add sert directement.",
  agentOff: "Désactivé : la phrase secrète est demandée une fois par lot d'approbations.",
  agentSwitch: "Utiliser ssh-agent pour les approbations",
  agentAsk: "Utiliser ssh-agent pour les approbations ?",
  agentEnable: "Activer",
  agentWarningTitle: "Tout programme de votre compte peut utiliser la clé",
  agentWarning:
    "Tant que la clé est chargée, un agent lancé sous votre compte pourrait approuver à votre place. Pour réduire ce risque, chargez-la avec ssh-add -c (confirmation à chaque usage) ou ssh-add -t 15m (déchargée après 15 minutes), et faites tourner les agents locaux sous un autre compte.",
};

export const rulesText = {
  project: "Projet",
  readOnlyTitle: "Définitions en lecture seule",
  readOnlyDetail:
    "Les règles sont écrites dans .spillway/rules.toml et versionnées avec le code. Ici, on choisit seulement les environnements où chacune est activée.",
  toProjects: "Aller aux projets",
  none: (project: string) => `Aucune règle pour ${project}`,
  noneDetail: "Le dossier .spillway/ de ce projet ne définit aucune règle. Ajoutez-en dans le dépôt : elles apparaîtront ici.",
  notRead: "Les règles de ce projet n'ont pas encore été lues.",
  unmanagedTitle: "Aucun orchestrateur ne gère ce projet",
  unmanagedDetail: "C'est l'orchestrateur qui lit les règles et les déclenche.",
  unknownTitle: "Règles inconnues",
  unknownDetail: (missing: string) => `Orchestrateur injoignable, ou trop ancien pour les règles : ${missing}.`,
  errorTitle: "Les règles n'ont pas pu être relues",
  errorDetail: (when: string | null) => (when ? `Celles affichées datent du ${when}.` : "Elles n'ont jamais été lues."),
  problemsTitle: "Le fichier des règles a des problèmes",
  workstationTitle: "Ces règles ne se déclenchent que poste allumé",
  workstationDetail: (project: string) => `L'orchestrateur de ${project} tourne sur le poste.`,
  changeOrchestrator: "Changer d'orchestrateur",
  stoppedTitle: "Aucune règle ne peut se déclencher",
  stoppedDetail: (project: string) => `L'orchestrateur de ${project} est arrêté.`,
  startOrchestrator: "Démarrer l'orchestrateur",
  missed: (at: string) => `Le passage de ${at} est manqué si le poste est éteint à cette heure-là.`,
  inactive: "est désactivé dans ce projet : la règle ne démarre pas.",
  inactiveLead: "L'agent",
  definition: "Définition",
  readOnly: "Lecture seule",
  when: "Quand",
  does: "Fait",
  agent: "Agent",
  run: "Run",
  level: (level: number) => `niveau ${level}`,
  instructions: "Consignes",
  definedIn: "Définie dans",
  file: ".spillway/rules.toml",
  runsOn: "S'exécute sur",
  dev: "Environnement dev",
  devWhy: "Cette règle lance un agent : un runner n'a ni agent ni secret.",
  runner: "Runner",
  runnerWhy: "Lancée comme un run, dans la file du runner.",
  next: "Prochain passage",
  activation: "Activation par environnement",
  noPlace: { dev: "Aucun environnement dev pour l'instant.", runner: "Aucun runner n'est rattaché à un environnement du projet." },
  switchName: (rule: string, environment: string) => `${rule} sur ${environment}`,
  on: "Activée",
  off: "Désactivée",
  applying: "Application…",
  enabled: (rule: string, environment: string) => `« ${rule} » activée sur ${environment}.`,
  disabled: (rule: string, environment: string) => `« ${rule} » désactivée sur ${environment}.`,
  placeReason: {
    unreachable: "Environnement injoignable.",
    not_cloned: "Le projet n'est pas cloné ici.",
    ambiguous: "Plusieurs projets portent ce nom ici : l'orchestrateur ne peut pas les distinguer.",
    incompatible: "spillway-env trop ancien pour les règles.",
  } as Record<string, string>,
  orchestratorDown: "L'orchestrateur ne tourne pas.",
  last: "Dernier passage",
  never: "Jamais exécutée",
  lastOn: (when: string, environment: string) => `${when} sur ${environment}`,
  history: "Historique des passages",
  historyOf: (rule: string) => `Historique des passages : ${rule}`,
  historyColumns: ["Quand", "Environnement", "Événement", "Résultat", "Durée", "Note"],
  historyFailed: "Historique inconnu : l'orchestrateur n'a pas répondu.",
  openTask: "Voir la tâche",
  openTaskOf: (when: string) => `Voir la tâche du passage du ${when}`,
  manage: "Gérer les règles",
  manageOf: (project: string) => `Gérer les règles de ${project}`,
  caption: (project: string) => `Règles de ${project}`,
  roleShort: { dev: "Dev", runner: "Runner" },
  placeState: (environment: string, enabled: boolean) => `${environment} : ${enabled ? "activée" : "désactivée"}`,
  agentOff: "Agent désactivé",
  count: (active: number, total: number) => (total === 0 ? "Aucune" : `${active} active${active > 1 ? "s" : ""} sur ${total}`),
};

/** What surrounds a page of the documentation, in the language of the page. */
export const documentationText = {
  fr: {
    name: "Français",
    language: "Langue de la documentation",
    pages: "Pages de la documentation",
    table: (heading: string) => `Tableau : ${heading}`,
    search: "Rechercher dans la documentation",
    found: (count: number) =>
      count === 0 ? "Aucune page ne correspond." : `${count} page${count > 1 ? "s" : ""} trouvée${count > 1 ? "s" : ""}.`,
    online: "En ligne",
    offline: "Disponible hors ligne",
    version: (version: string) => `Version ${version}`,
    open: "Ouvrir en ligne",
    openFailed: (reason: string) => `La page ne s'ouvre pas : ${reason}`,
    isOnline: "Cette page se lit sur le site de documentation.",
    noNetwork: "Pas de connexion : cette page n'est pas incluse dans l'application.",
    help: "Aide de cet écran",
    full: "Ouvrir dans Documentation",
    close: "Fermer l'aide",
  },
  en: {
    name: "English",
    language: "Language of the documentation",
    pages: "Documentation pages",
    table: (heading: string) => `Table: ${heading}`,
    search: "Search the documentation",
    found: (count: number) => (count === 0 ? "No page matches." : `${count} page${count > 1 ? "s" : ""} found.`),
    online: "Online",
    offline: "Available offline",
    version: (version: string) => `Version ${version}`,
    open: "Open online",
    openFailed: (reason: string) => `The page does not open: ${reason}`,
    isOnline: "This page is on the documentation site.",
    noNetwork: "No connection: this page is not included in the application.",
    help: "Help for this screen",
    full: "Open in Documentation",
    close: "Close help",
  },
};
/** The models of a level, and the two answers to a task that waits for the highest one. */
export const levelText = {
  reading: "Lecture de la matrice…",
  noMatrix: "Matrice illisible sur ce poste : lancez « spillway routing check ».",
  modelsOf: (level: number) => `Modèles du niveau ${level}, dans l'ordre où la matrice les prend`,
  excluded: "écarté : projet privé",
  noModel: "Aucun modèle à ce niveau.",
  source: "Matrice de ce poste (routing.toml) ; l'orchestrateur applique sa copie.",
  picked: "La matrice choisit le modèle : le premier disponible du niveau, gratuit d'abord, puis abonnement. Il n'y a pas de choix manuel.",
  goesUp: (level: number, top: number) =>
    level < top - 1
      ? `Si le niveau est épuisé, la tâche monte, jusqu'au niveau ${top - 1} sans validation : jamais de descente.`
      : "Si le niveau est épuisé, la tâche attend : jamais de descente.",
  topWaits: (top: number) =>
    `Niveau ${top} : la tâche attend votre validation avant tout usage des modèles du niveau ${top} ci-dessous.`,
  approveNow: (top: number) =>
    `Je valide maintenant les modèles du niveau ${top} ci-dessous pour cette tâche seulement, tentatives et relectures comprises. Sinon, elle attend ma validation.`,
  approvalRefused: "La tâche est créée, mais la validation a été refusée. La tâche attend toujours votre validation.",
  openCreated: "Voir la tâche",
  createdWaits: "La tâche est créée ; sans votre validation, elle attend.",
  remote: (repository: string) =>
    `L'orchestrateur est distant : seul le compte opérateur valide, pour le dépôt ${repository}.`,
  noRepository:
    "Validation impossible d'ici : le dépôt de ce projet est inconnu, ou diffère d'un environnement à l'autre.",
  recorded: "Validation enregistrée. L'orchestrateur la prend en compte en moins d'une minute.",
  byDefault: {
    project: (top: number) => `Ce projet utilise le niveau ${top} par défaut : il remplace le niveau choisi.`,
    role: (top: number) => `Ce rôle d'agent utilise le niveau ${top} par défaut : il remplace le niveau choisi.`,
  },
  movedUp: (level: number, top: number) =>
    `Cette tâche de niveau ${level} a maintenant besoin d'un modèle du niveau ${top}.`,
  approveAllows: (top: number) =>
    `Valider autorise les modèles du niveau ${top} ci-dessous pour cette tâche seulement, dans ce dépôt : tentatives suivantes et relectures comprises. La validation est inscrite au journal.`,
  lower: (level: number) => `Passer au niveau ${level}`,
  lowerDoes: (level: number, top: number) =>
    `Passer au niveau ${level} retire la demande : la matrice prend un modèle de ce niveau, et la tâche ne revient au niveau ${top} qu'après des échecs, avec votre validation.`,
  noLower: "Le niveau ne peut pas être baissé : le projet ou le rôle d'agent utilise le plus haut par défaut.",
  lowerTitle: (title: string, level: number) => `Passer « ${title} » au niveau ${level} ?`,
  lowerDetail: "Le niveau d'une tâche ne se remonte pas depuis l'application.",
  lowered: (level: number) => `Tâche passée au niveau ${level}.`,
  approveNeedsMatrix: "La validation demande la matrice de ce poste.",
};

/** The list of environments and the settings changed from the page of one. */
export const envSettingsText = {
  // `spare`: left out when the room is short. The state and the address say it, and so does the page.
  columns: [
    "Environnement",
    "Rôles",
    { name: "Accès", class: "spare" },
    "État",
    "spillway-env",
    { name: "Compatibilité", class: "spare" },
    "Limite",
    "Utilisation",
  ],
  actions: "Actions",
  check: "Vérifier",
  checkOf: (name: string) => `Vérifier la connexion de ${name}`,
  detail: "Détail",
  detailOf: (name: string) => `Détail de ${name}`,
  runs: (most: number) => `${most} run${most > 1 ? "s" : ""}`,
  runsUsed: (used: number, most: number) => `${used} / ${most} run${most > 1 ? "s" : ""}`,
  edit: "Modifier",
  editRoles: "Modifier les rôles",
  editRunner: "Modifier le runner",
  apply: "Appliquer",
  save: "Enregistrer",
  sending: "Envoi en cours…",
  notAnswering: (name: string) => `${name} ne répond pas : rien ne peut y être changé.`,
  requested: (name: string) => `Demande envoyée : le service root de ${name} l'applique.`,
  rolesTitle: (name: string) => `Rôles de ${name}`,
  rolesLegend: "Rôles",
  rolesLocal: "Ce poste n'a pas de service root : le changement est appliqué tout de suite. Ajouter Orchestrateur télécharge spillway-orchestrator, ce qui peut prendre quelques minutes.",
  rolesRemote: (name: string) => `La demande est déposée sur ${name} : son service root la vérifie puis l'applique. Jusque-là la fiche montre les anciens rôles, et un refus du service n'apparaît pas ici.`,
  rolesSaved: (name: string) => `Rôles de ${name} mis à jour.`,
  senseiStays: "Ce poste est le sensei : ce rôle est permanent.",
  keepOneRole: "Gardez au moins un rôle parmi Dev, Runner et Orchestrateur. Pour arrêter l'environnement, retirez-le.",
  devHolds: (count: number) => `Dev ne peut pas être retiré : ${count} atelier${count > 1 ? "s" : ""} existe${count > 1 ? "nt" : ""} encore ici. Supprimez-les ou attendez leur fusion.`,
  runnerQueued: (count: number) => `Runner ne peut pas être retiré : ${count} run${count > 1 ? "s" : ""} dans la file. Attendez qu'elle se vide.`,
  runnerFeeds: (names: string[]) => `Runner ne peut pas être retiré : des runs arrivent de ${names.join(", ")}. Détachez d'abord ${names.length > 1 ? "ces environnements" : "cet environnement"}.`,
  orchestratorRuns: (projects: string[]) => `Orchestrateur ne peut pas être retiré : l'orchestrateur de ${projects.join(", ")} tourne ici. Déplacez-le d'abord.`,
  runner: "Runner",
  runnerTitle: (name: string) => `Runner de ${name}`,
  runnerLocal: "Les runs de ce poste (vérifications, tests…) partent vers ce runner. Ce poste n'a pas de service root : le changement est appliqué tout de suite.",
  runnerRemote: (name: string) => `Les runs de ${name} (vérifications, tests…) partent vers ce runner. La demande passe par le service root de l'environnement.`,
  runnerSaved: (name: string) => `Runner de ${name} mis à jour.`,
  noRunner: "Aucun : exécuter les runs ici",
  noOtherRunner: "Aucun autre environnement n'a le rôle Runner.",
  runnerNeedsRoot: (runner: string, name: string) => `${name} refuse ${runner} : il ne peut pas vérifier que c'est un runner. Rattachez-le en root (runq-client-setup, puis SPILLWAY_RUNNER dans environment.conf).`,
  identity: "Identité Git",
  configure: "Configurer",
  configureIdentity: "Configurer l'identité Git",
  identityTitle: (name: string) => `Identité Git de ${name}`,
  identityLead: "Les commits des agents et les vôtres portent le nom de l'opérateur et l'e-mail de la forge. Les adresses restent sur l'environnement : Spillway ne les relit pas, il sait seulement si elles sont définies.",
  identityBoth: "Les deux adresses sont enregistrées ensemble : saisissez les deux. L'enregistrement retire aussi user.name et user.email de la configuration Git globale.",
  addressLabel: { github: "E-mail GitHub", gitlab: "E-mail GitLab" },
  addressSet: "défini, à saisir de nouveau",
  addressExample: "id+nom@users.noreply.github.com",
  addressInvalid: "Cette adresse n'est pas acceptée : lettres sans accent, chiffres et . _ + - autour d'un seul @.",
  noreply: "L'adresse « noreply » de la forge évite d'exposer la vôtre dans l'historique.",
  identitySaved: "Identité Git enregistrée.",
  identityUnknown: "Inconnue : l'environnement ne la donne pas.",
  operator: "Opérateur",
  operatorHint: "Le nom de l'opérateur est SPILLWAY_OPERATOR dans environment.conf.",
  githubEmail: "E-mail GitHub",
  gitlabEmail: "E-mail GitLab",
  configOnly: "Config. seule",
  defined: "défini",
  undefined: "non défini",
  yes: "oui",
  no: "non",
  rolesRemoved: (name: string, removed: string[]) => `${name} est ajouté. La demande remplace tous ses rôles : elle retirerait ${removed.join(", ")}.`,
  rolesInPlaceUnknown: (name: string) => `${name} est ajouté, mais ses rôles en place sont inconnus. La demande remplace tous ses rôles : elle peut en retirer.`,
  rolesAsked: (asked: string[]) => `Rôles demandés : ${asked.join(", ")}.`,
  keepRoles: "Garder les rôles en place",
  replaceRoles: "Remplacer les rôles",
  orchestratorUnknown: "État de l'orchestrateur : état inconnu. S'il suit des projets, son retrait les interrompt.",
  orchestratorConfirm: "Retirer Orchestrateur sans connaître son état",
  signature: "Les commits des agents signent <opérateur> via Spillway Agent (<modèle>). Les adresses ne quittent pas l'environnement.",
};

/** When the system is told, by setting. The alerts themselves are written by the core. */
export const alertCases = {
  task_done: "Une tâche se termine",
  task_failed: "Une tâche échoue",
  review: "Une revue attend votre décision",
  approval: "Une tâche de niveau 5 attend votre validation",
  commands: "Une commande attend votre accord",
  run_failed: "Un run échoue",
  threshold: "Le CPU ou la mémoire dépasse son seuil",
  unreachable: "Un environnement devient injoignable",
  pull_request_merged: "Une PR est fusionnée et son atelier supprimé",
  update: "Une mise à jour est disponible",
};

const counts = (running: number, waiting: number) =>
  `${running} ${running > 1 ? "tâches" : "tâche"} en cours · ${waiting} à traiter`;

/** The rubric of the notifications. The menu has the words of `src-tauri/src/desktop.rs`. */
export const alertsText = {
  when: "Notifier le système quand…",
  scope:
    "Mêmes catégories que la section Notifications, qui garde tout. Ces réglages ne décident que des alertes du système. Elles ne montrent jamais un titre, une branche, une commande ou un message.",
  area: "Zone de notification",
  icon: "Afficher l'icône dans la zone de notification",
  noArea: "Ce bureau n'a pas de zone de notification : fermer la fenêtre quitte Spillway.",
  background: "Rester en arrière-plan quand on ferme la fenêtre",
  backgroundNote: "Nécessite l'icône. Les notifications continuent d'arriver.",
  iconFirst: "Activez d'abord l'icône dans la zone de notification.",
  test: "Tester une notification",
  tested: "Notification envoyée. Si rien ne s'affiche, vérifiez les réglages de notification du système.",
  preview: "Aperçu de l'icône",
  previewName: (running: number, waiting: number) =>
    `Aperçu du menu de l'icône : ${counts(running, waiting)}, Ouvrir Spillway, pause des notifications, Quitter`,
  state: counts,
  open: "Ouvrir Spillway",
  pause: "Mettre les notifications en pause",
  resume: "Reprendre les notifications",
  quit: "Quitter",
  settings: "Réglages",
  settingsAbout: "Réglages des notifications",
};

/** The SSH key of this workstation, which Git shows to GitHub. */
export const ownKeyText = {
  title: {
    create: "Créer la clé SSH de ce poste",
    open: "Ouvrir la clé SSH de ce poste",
    recover: "Retrouver la clé publique",
  },
  createLead: "GitHub reconnaît ce poste grâce à elle. Sa partie privée ne quitte jamais ce poste.",
  openLead: ["Clé", ". Spillway garde la phrase en mémoire jusqu'à sa fermeture, jamais sur le disque."],
  recoverLead: [
    "Spillway la recalcule depuis",
    ", sans modifier ce fichier. Si la clé n'a pas de phrase secrète, laissez le champ vide.",
  ],
  passphrase: "Phrase secrète",
  passphraseOf: "Phrase secrète de la clé",
  hint: (min: number) =>
    `${min} caractères au moins. Gardez-la dans votre gestionnaire de mots de passe : Spillway ne l'enregistre pas et ne peut pas la retrouver.`,
  hintOf: "La phrase de cette clé, pas votre mot de passe GitHub.",
  repeat: "Répétez la phrase secrète",
  show: "Afficher",
  showWhat: "la phrase secrète",
  without: "Créer la clé sans phrase secrète",
  withoutTitle: "Clé utilisable par tout programme de votre session.",
  withoutDetail: "Avec elle, tout programme lancé sous votre compte, agents compris, pourra envoyer du code sur vos dépôts sans rien vous demander.",
  place: "La clé est créée dans le dossier .ssh de votre compte.",
  asked: "Spillway demandera la phrase une fois à chaque ouverture de l'application, au premier accès à GitHub.",
  tooShort: (min: number) => `Il faut ${min} caractères au moins.`,
  different: "Les deux phrases sont différentes.",
  missing: "Saisissez la phrase secrète.",
  submit: { create: "Créer la clé", open: "Ouvrir la clé", recover: "Retrouver la clé" },
  working: "En cours…",
  back: "Retour",
  addTitle: "Ajoutez la clé à votre compte GitHub",
  addSay: "Elle donne accès aux dépôts de votre compte : ajoutez-la à votre compte, pas à un dépôt.",
  created: "Clé créée sur ce poste.",
  recovered: "Clé publique retrouvée.",
  name: "Titre",
  value: "Clé",
  todo: [
    "Collez la clé dans **Key**.",
    "Laissez **Key type** sur **Authentication Key**.",
    "Cliquez sur **Add SSH key**.",
    "Revenez ici et lancez la vérification.",
  ],
  caption: "Settings, puis SSH and GPG keys.",
  copyAndOpen: "Copier la clé et ouvrir GitHub",
  openAgain: "Rouvrir GitHub",
  verify: "J'ai ajouté la clé, vérifier",
  copied: "Clé copiée. Une fois ajoutée sur GitHub, lancez la vérification.",
  notCopied: "La clé n'a pas pu être copiée : copiez-la avec le bouton à côté d'elle.",
};
/** The start-up of a workspace and the runs launched from it. */
export const startText = {
  title: "Démarrage en cours",
  failedTitle: "Étapes du démarrage",
  steps: {
    worktree: "Création du worktree",
    containers: "Démarrage des conteneurs",
    route: "Enregistrement de la route",
    unrecognised: "Étape inconnue",
  },
  state: { done: "Terminé", current: "En cours…", pending: "En attente", failed: "Échec" },
  unknownStep: "Cet environnement n'indique pas l'étape en cours : sa version de spillway-env diffère de celle de l'application.",
  announce: (step: string, index: number, total: number) => `Démarrage : ${step}, étape ${index} sur ${total}.`,
  ready: "Atelier démarré.",
  failed: "Le démarrage a échoué.",
  failedAt: (step: string) => `Le démarrage a échoué à l'étape : ${step}.`,
};
export const workspaceRunText = {
  title: "Runs",
  none: "Aucun run lancé depuis cet atelier.",
  noRunner: "Aucun environnement n'a le rôle runner : aucun run à lire.",
  unknown: (names: string) => `Runs inconnus sur ${names} : le runner ne répond pas.`,
  latestOnly: "Seuls les derniers runs de chaque runner sont lus.",
};
/** The state of a container, as `workspace.stats` names it; one not known is shown as it is. */
const containerStates: Record<string, string> = {
  created: "Créé",
  running: "En marche",
  exited: "Arrêté",
  unknown: "Inconnu",
};
export const containerStateText = (state: string) =>
  Object.hasOwn(containerStates, state) ? containerStates[state] : state;

export const guidedText = {
  about: "Une étape à la fois. Votre progression est gardée si vous quittez.",
  steps: "Étapes",
  state: { todo: "À faire", current: "En cours", checked: "Vérifiée" },
  position: (at: number, count: number) => `Étape ${at} sur ${count}`,
  quit: "Quitter et reprendre plus tard",
  help: "Aide pour cette étape",
  copy: (what: string) => `Copier : ${what}`,
  next: "Continuer",
  previous: "← Étape précédente",
  again: "Rouvrir la page",
  retry: "Réessayer",
  allChecked: "Tout a été vérifié auprès de GitHub.",
  finish: "Terminer",
  comeBack: "Revenez ici quand c'est fait : la suite est détectée toute seule.",
};

/** The rulesets of GitHub and the settings of a repository. */
export const rulesetState: Record<ShownState, string> = {
  off: "Désactivée",
  missing: "Manquante",
  gap: "Écart",
  extra: "Non attendue",
  unread: "Non vérifiée",
  ok: "Conforme",
};
const rulesetMeaning: Record<ShownState, string> = {
  off: "Présente sur GitHub, mais désactivée : elle ne protège rien.",
  missing: "Attendue par le projet, mais absente du dépôt.",
  gap: "Active, mais différente de l'attendu.",
  extra: "Présente sur GitHub, absente de la définition du projet.",
  unread: "Spillway n'a pas pu lire GitHub.",
  ok: "Active et identique à l'attendu.",
};
/** By field of the definition. */
const pointName: Record<string, string> = {
  target: "Cible",
  covers: "Branches visées",
  except: "Exceptions",
  pull_request: "Pull request obligatoire",
  approvals: "Approbations",
  dismiss_stale_approvals: "Approbations annulées par un nouveau commit",
  code_owners: "Relecture par les propriétaires du code",
  last_push_approval: "Dernier envoi approuvé par une autre personne",
  resolved_threads: "Discussions résolues avant fusion",
  merge_methods: "Méthodes de fusion",
  reviews: "Revues exigées par Spillway",
  checks: "Contrôles du projet",
  block_creation: "Création interdite",
  block_update: "Modification directe interdite",
  block_deletion: "Suppression interdite",
  block_force_push: "Réécriture interdite (force push)",
  linear_history: "Historique linéaire",
  signed_commits: "Commits signés",
  others: "Autres conditions, inconnues de la définition",
};
const targetName: Record<string, string> = { branch: "Branches", tag: "Tags" };
const jobReason: Record<JobReason, string> = {
  variable: "nom variable",
  "not-on-pull-requests": "pas lancé sur les pull requests",
  "some-pull-requests": "pas lancé sur toutes les pull requests",
  twice: "nom présent deux fois",
  elsewhere: "défini dans un autre dépôt",
  name: "nom non accepté",
};

export const reviewsText = {
  title: "Revues exigées",
  kind: { code: "Pull request", security: "Sécurité" },
  reason: jobReason,
  absent: "introuvable dans la CI",
  unsure: "non vérifié : un fichier de CI n'a pas pu être lu",
  about: "Ces deux jobs de la CI doivent réussir avant une fusion. Les autres contrôles ne regardent que le projet.",
  choose: "Choisir",
  chooseName: "Choisir les jobs des deux revues",
  reading: "Lecture de la CI…",
  waiting: (number: number) => `Changement en attente : PR #${number}`,
  waitingDetail: (asked: { code: string; security: string } | null) =>
    `${asked ? `Revue de la pull request : ${asked.code}. Revue de sécurité : ${asked.security}. ` : ""}Le choix s'applique une fois la pull request fusionnée.`,
  openRequest: "Ouvrir la PR",
  blocked: (number: number) => `La PR #${number} attend déjà sa relecture.`,
  unreadTitle: "GitHub est injoignable",
  unreadDetail: "La CI du projet ne peut pas être lue. Le choix actuel ne change pas.",
  retry: "Réessayer",
  retryName: "Réessayer de lire la CI",
  dialogTitle: "Choisir les deux revues",
  lead: "Choisissez les jobs de la CI qui font ces revues. GitHub exige des jobs entiers, pas des steps.",
  field: { code: "Revue de la pull request", security: "Revue de sécurité" },
  hint: "Un autre job que la revue de la pull request.",
  placeholder: "Choisir un job",
  taken: "déjà choisi pour l'autre revue",
  option: (name: string, files: string[], why: string | null) => `${name} · ${files.join(" et ")}${why ? ` (${why})` : ""}`,
  note: "Liste lue dans .github/workflows, sur la branche par défaut. Le choix s'écrit dans .spillway/project.toml. Après la fusion, mettez à jour la règle sur GitHub : elle exige encore les anciens noms.",
  unreadFiles: (files: string[]) => `Fichiers non lus, leurs jobs manquent ici : ${files.join(", ")}.`,
  noneTitle: "La CI n'a encore aucun job à proposer",
  noneDetail: "Aucun fichier de .github/workflows ne lance de job sur les pull requests. Ajoutez-y vos deux revues, puis relisez la CI.",
  readAgain: "Relire la CI",
  noneAdvice: (code: string, security: string) => `Nommez ces deux jobs ${code} et ${security} : il n'y aura alors rien à choisir.`,
  submit: "Ouvrir une pull request",
  opened: (number: number) => `Pull request #${number} ouverte.`,
};

export const rulesetText = {
  title: "Règles GitHub",
  readAt: (when: string) => `Lues à ${when}`,
  lastRead: (when: string) => `GitHub injoignable, dernière lecture à ${when}`,
  check: "Vérifier",
  checkName: "Vérifier les règles GitHub",
  reading: "Lecture de GitHub…",
  readingFailed: "GitHub n'a pas pu être lu.",
  link: "Lier un compte GitHub",
  toFix: (count: number) => `${plural(count, "règle GitHub", "règles GitHub")} à corriger.`,
  allGood: "Toutes les règles attendues sont conformes.",
  count: (count: number, state: ShownState) => {
    const words: Record<ShownState, [string, string]> = {
      off: ["désactivée", "désactivées"],
      missing: ["manquante", "manquantes"],
      gap: ["écart", "écarts"],
      extra: ["non attendue", "non attendues"],
      unread: ["non vérifiée", "non vérifiées"],
      ok: ["conforme", "conformes"],
    };
    return plural(count, ...words[state]);
  },
  list: "Règles à corriger",
  others: (count: number, all: boolean) => `${all ? "Voir les règles" : "Voir les autres règles"} (${count})`,
  detail: "Voir le détail",
  detailName: (rule: string) => `Voir le détail de la règle ${rule}`,
  meaning: (state: ShownState) => rulesetMeaning[state],
  wasRead: (state: RulesetState) => `À la dernière lecture : ${rulesetState[state].toLowerCase()}.`,
  inherited: "Elle vient de l'organisation : elle se corrige dans les réglages de celle-ci.",
  /** A point that differs, in a sentence. */
  pointDiffers: (name: string, difference: string) => `${name} : ${difference}`,
  difference: (missing: string[], extra: string[]) =>
    [missing.length ? `manque ${missing.join(", ")}` : "", extra.length ? `en trop ${extra.join(", ")}` : ""].filter(Boolean).join(" ; "),
  instead: (actual: string, expected: string) => `${actual} au lieu de ${expected}`,
  notInPlan:
    "L'offre GitHub de ce compte ne propose pas les règles sur un dépôt privé. Les règles attendues ne protègent donc rien ici.",
  refused: "GitHub ne laisse pas votre app lire les règles de ce dépôt : aucune n'est vérifiée.",
  invalid:
    "La définition du projet, sur la branche par défaut, n'est pas valide : Spillway ne sait pas quelles règles sont attendues. Corrigez .spillway/project.toml.",
  undeclared: "Ce projet ne dit pas quelles règles il attend.",
  undeclaredDetail: (names: string[]) =>
    names.length
      ? `${plural(names.length, "règle lue", "règles lues")} sur GitHub : ${names.join(", ")}. Sans attendu, Spillway ne peut pas dire si ${names.length > 1 ? "elles conviennent" : "elle convient"}.`
      : "Aucune règle n'a été lue sur GitHub.",
  declare: "Déclarer les règles attendues",
  declareLead:
    "Elles s'écrivent dans .spillway/project.toml et se relisent en pull request. Spillway lit toujours la version de la branche par défaut : un agent ne peut pas changer l'attendu depuis sa branche.",
  template: "Modèle de règles",
  templateNote: "Le projet choisit ses branches. Spillway exige deux contrôles, la revue de la pull request et la revue de sécurité. La CI du projet les lance et les publie sous les noms de [github.reviews] : sans résultat publié, GitHub bloque les fusions.",
  copyTemplate: "Copier le modèle",
  copyFailed: "La copie a échoué : sélectionnez le modèle.",
  templateCopied: "Modèle copié. Collez-le dans .spillway/project.toml.",
  close: "Fermer",
  caption: "Attendu et état sur GitHub",
  columns: ["Point", "Attendu", "Sur GitHub", "Résultat"],
  point: (field: string, target: string) => (field === "covers" && target === "tag" ? "Tags visés" : (pointName[field] ?? field)),
  value: (field: string, value: RulesetValue): string => {
    if (value === null || (Array.isArray(value) && value.length === 0)) return "Aucun";
    if (typeof value === "boolean") return value ? "Oui" : "Non";
    if (Array.isArray(value)) return value.join(", ");
    return field === "target" ? (targetName[String(value)] ?? String(value)) : String(value);
  },
  state: "État",
  active: "Active",
  noRule: "Aucune règle",
  inactive: "Désactivée",
  absent: "Absente",
  same: "Identique",
  different: "Différent",
  unexpected: "Non attendu",
  bypass: "Qui peut la contourner",
  bypassUnknown: "Non lisible par Spillway",
  bypassResult: "Non vérifiable",
  ownChecks: "Hors de Spillway",
  notCompared: "Non comparé",
  fix: "Corriger",
  how: {
    off: "Sur GitHub, ouvrez la règle, passez « Enforcement status » sur « Active », puis enregistrez.",
    gap: "Sur GitHub, ouvrez la règle, corrigez les points signalés ci-dessus, puis enregistrez.",
    missing: "Enregistrez le fichier de la règle, puis sur GitHub choisissez « New ruleset », puis « Import a ruleset ».",
  },
  neverChanges: "Spillway ne modifie pas les règles lui-même.",
  again: "Vérifier à nouveau",
  unchanged: "Rien n'a changé sur GitHub.",
  nowGood: "Règle conforme.",
  open: "Ouvrir la règle sur GitHub",
  save: "Enregistrer le fichier et ouvrir GitHub",
  saved: (files: string[]) =>
    `${files.length > 1 ? "Fichiers enregistrés" : "Fichier enregistré"} dans vos téléchargements : ${files.join(", ")}`,
};
export const repositoryText = {
  card: "Réglages du dépôt sur GitHub",
  progress: (done: number, count: number) => `${done} sur ${count} ${done > 1 ? "vérifiés" : "vérifié"}`,
  finish: "Terminer les réglages",
  finished: "Réglages du dépôt vérifiés.",
  stateOf: { done: "fait", todo: "à faire", unknown: "non vérifié" },
  name: "Régler le dépôt",
  end: "Le dépôt est réglé",
  endWithout: "Les règles ne sont pas vérifiées. Le reste l'a été auprès de GitHub.",
  unverified: "Non vérifié.",
  steps: {
    access: {
      short: "Accès de l'app",
      title: "Donnez accès au dépôt",
      say: (repository: string) => `Votre app est limitée à certains dépôts. Ajoutez ${repository} à la liste, puis enregistrez.`,
      action: "Ouvrir la page de l'app",
      waiting: "En attente de l'accès…",
      ok: (repository: string) => `L'app a accès à ${repository}.`,
      picture: "Section Repository access.",
    },
    key: {
      short: "Clés de déploiement",
      waiting: (environment: string) => `Test de la clé depuis ${environment}…`,
      ok: "Les clés des environnements joignables sont actives.",
      unknown: "GitHub n'a pas pu être joint depuis l'environnement : la clé n'est pas vérifiée.",
    },
    rules: {
      short: "Règles",
      title: "Mettez les règles en place",
      say: "Spillway prépare les fichiers des règles manquantes. Les autres se corrigent sur la même page.",
      importTodo: "Choisissez **New ruleset**, puis **Import a ruleset**, une fois par fichier.",
      offTodo: "Ouvrez chaque règle désactivée et passez-la sur **Active**.",
      gapTodo: "Corrigez les écarts listés ci-dessus.",
      action: (files: number) =>
        files === 0 ? "Ouvrir les règles sur GitHub" : files === 1 ? rulesetText.save : `Enregistrer les ${files} fichiers et ouvrir GitHub`,
      waiting: "Lecture des règles sur GitHub…",
      ok: "Toutes les règles attendues sont conformes.",
      without: "Continuer sans les règles",
      picture: "Settings, puis Rules, puis Rulesets.",
    },
    branch: {
      short: "Branche par défaut",
      title: "Choisissez la branche par défaut",
      say: (expected: string, actual: string) =>
        `Le projet attend ${expected}, GitHub utilise ${actual}. Les pull requests partiraient vers la mauvaise branche.`,
      todo: (expected: string) => ["Dans **Default branch**, cliquez sur les deux flèches.", `Choisissez **${expected}**, puis **Update**.`],
      action: "Ouvrir les réglages du dépôt",
      waiting: "Lecture de la branche par défaut…",
      ok: "Branche par défaut conforme.",
      picture: "Settings, page General.",
    },
  },
};

/** The change of group of a project. */
export const regroupText = {
  change: "Changer",
  changeName: "Changer de groupe",
  title: (project: string) => `Groupe de ${project}`,
  none: "Aucun groupe",
  apply: "Appliquer",
  about:
    "Le clone passe dans le dossier du groupe sur chaque environnement, et l'identifiant du projet change. Les commandes déjà approuvées seront à relire et à approuver de nouveau.",
  workspaces: (count: number, project: string) =>
    `Refusé tant que ${count > 1 ? `${count} ateliers existent` : "un atelier existe"} : changer de groupe déplace le clone de ${project} sur chaque environnement. Supprimez d'abord ses ateliers.`,
  managed: (where: string) =>
    `Refusé tant que l'orchestrateur gère ce projet (${where}) : il le connaît par son identifiant actuel. Retirez-lui d'abord ce projet.`,
  silent: (environments: string) => `Refusé tant que des environnements ne répondent pas : ${environments}. Le projet doit changer partout à la fois.`,
  noClone: "Ce projet n'est cloné sur aucun environnement.",
  done: "Groupe enregistré.",
};

/** The repositories whose agents may run without isolation on an environment. */
export const trustText = {
  title: "Dépôts fiables",
  about:
    "Aucun dépôt n'est fiable par défaut. Les agents d'un dépôt fiable peuvent tourner ici en mode Standard, sans isolation : ils atteignent alors tout ce que le compte des agents atteint sur cette machine. C'est l'environnement qui décide, jamais le dépôt.",
  localTitle: "Sur ce poste, cette liste est un rappel, pas un contrôle",
  localDetail:
    "Vous et les agents locaux partagez un compte : l'un d'eux pourrait modifier la liste. Sur un environnement distant, seul le compte opérateur le peut.",
  problemTitle: "La liste ne peut pas être utilisée : aucun dépôt n'est fiable",
  problemDetail: "Faites corriger la liste sur l'environnement. D'ici là, seuls les agents isolés y tournent.",
  reading: "Lecture des dépôts fiables…",
  silent: "Inconnus tant que l'environnement ne répond pas.",
  none: "Aucun dépôt sur cet environnement.",
  caption: (environment: string) => `Dépôts de ${environment} et confiance accordée`,
  columns: ["Dépôt", "Confiance", "Ce que cela change", "Actions"],
  state: { trusted: "Fiable", untrusted: "Non fiable", absent: "Fiable, mais absent" },
  mode: (name: string) => `agents en mode ${name}`,
  modeUnknown: "mode des agents inconnu",
  notThere: "Aucun clone sur cet environnement",
  effect: {
    trusted: "Ses agents peuvent tourner sans isolation.",
    shared: "Une tâche de niveau 5 exige quand même un sandbox ou un conteneur : cette machine est partagée.",
    isolated: "Ses agents tournent isolés. Rien à faire.",
    refusedTitle: "Aucun agent ne démarre ici",
    refused: ": le mode Standard est refusé pour un dépôt non fiable.",
    unknown: "Ses agents ne démarrent ici qu'en mode Sandbox ou Conteneur.",
    absent: "La confiance reste après le retrait d'un dépôt. S'il est cloné ici plus tard, il sera fiable d'office.",
  },
  trust: "Déclarer fiable…",
  trustName: (repository: string, environment: string) => `Déclarer fiable… ${repository} sur ${environment}`,
  untrust: "Retirer la confiance…",
  untrustName: (repository: string, environment: string) => `Retirer la confiance… à ${repository} sur ${environment}`,
  changeMode: "Changer le mode des agents",
  changeModeName: (project: string) => `Changer le mode des agents de ${project}`,
  addTitle: (repository: string, environment: string) => `Déclarer ${repository} fiable sur ${environment} ?`,
  addLead: "Vous dites à cet environnement que vous faites confiance à ce que ce dépôt fait exécuter à ses agents.",
  changes: "Ce que cela change",
  standard: (project: string, environment: string, isolated: boolean) =>
    `Les agents de ${project} ${isolated ? "pourront tourner" : "démarreront"} en mode Standard sur ${environment}, sans isolation.`,
  reach: (others: string[]) =>
    `Un agent sans isolation atteint tout ce que le compte des agents atteint sur cette machine${others.length ? `, dont ${others.length > 1 ? "les dépôts" : "le dépôt"} ${others.join(", ")} et ${others.length > 1 ? "leurs clés" : "sa clé"} de déploiement` : ""}.`,
  notTheFolder: "La confiance porte sur le dépôt, pas sur son dossier : un autre dépôt cloné sous le même nom ne sera pas fiable.",
  topLevel: "Une tâche de niveau 5 restera refusée en mode Standard ici, parce que la machine est partagée.",
  otherWay: "Autre possibilité, sans accorder la confiance : passer le projet en Sandbox ou en Conteneur.",
  read: "J'ai relu ce dépôt et ce qu'il fait exécuter à ses agents.",
  notRead: "Cochez la case pour continuer.",
  add: "Déclarer fiable",
  added: (repository: string, environment: string) => `${repository} est fiable sur ${environment}.`,
  removeTitle: (repository: string, environment: string) => `Retirer la confiance à ${repository} sur ${environment} ?`,
  removeStandard: (project: string, environment: string) =>
    `${project} est en mode Standard : plus aucun de ses agents ne démarrera sur ${environment}. Ses prochaines tâches attendront votre décision, sans consommer d'essai.`,
  removeUnknown: (project: string, environment: string) =>
    `Les agents de ${project} ne démarreront plus sur ${environment} en mode Standard. Isolés, ils continuent.`,
  removeIsolated: (project: string) => `Les agents de ${project} tournent isolés : rien ne change pour eux.`,
  removeAbsent: "Ce dépôt n'est pas sur cet environnement : rien ne s'arrête.",
  running: (count: number) =>
    `${count > 1 ? `${count} sessions en cours ne sont pas arrêtées` : "La session en cours n'est pas arrêtée"} : arrêtez la tâche si vous ne faites plus confiance à ce dépôt.`,
  remove: "Retirer la confiance",
  removed: (repository: string, environment: string) => `Confiance retirée à ${repository} sur ${environment}.`,
  /** On the page of a project, for each of its environments. */
  place: {
    title: "Dépôt fiable",
    isolated: "Non fiable · agents isolés",
    refused: "Non fiable · aucun agent",
    unknown: "Inconnu : environnement à mettre à jour",
    about: "Décidé sur chaque environnement, par l'opérateur. Sans cette confiance, les agents ne tournent qu'en Sandbox ou en Conteneur.",
    refusedTitle: (environments: string[]) => `Aucun agent ne démarre sur ${environments.join(", ")}`,
    refusedDetail: (repository: string) =>
      `${repository} n'y est pas déclaré fiable, et le projet est en mode Standard. Déclarez le dépôt fiable sur l'environnement, ou passez le projet en Sandbox ou en Conteneur.`,
  },
  /** On a task whose agents no environment accepts. */
  wait: {
    title: "En attente de votre décision : isolation exigée",
    nowhere: (project: string) => `Aucun environnement de ${project} n'accepte ses agents.`,
    untrusted: (environment: string, repository: string) =>
      `Sur ${environment}, ${repository} n'est pas déclaré fiable et le projet est en mode Standard.`,
    level: (environment: string, level: number) =>
      `${environment} est une machine partagée : une tâche de niveau ${level} y exige un sandbox ou un conteneur, même pour un dépôt fiable.`,
    free: "La tâche n'a consommé aucun essai et reprendra seule.",
    overTitle: "La tâche va reprendre",
    over: "Rien n'empêche plus ses agents de démarrer : l'orchestrateur la reprendra seul, sans consommer d'essai.",
  },
  help: (environment: string) =>
    `Seul le compte opérateur de ${environment} peut modifier cette liste : aucun agent ne le peut. Demandée pour ce changement, puis oubliée.`,
};

export const agentModeText = {
  title: "Mode des agents",
  name: { standard: "Standard", sandbox: "Sandbox", container: "Conteneur", unknown: "Mode inconnu" },
  detail: {
    standard: "Sessions d'agents classiques, sans isolation entre elles.",
    sandbox: "Chaque session tourne dans un bac à sable du système.",
    container: "Un conteneur par agent, avec seulement son atelier monté.",
    unknown: "Cette version de Spillway ne connaît pas le mode déclaré.",
  },
  where: "Se règle dans .spillway/project.toml (agents.isolation).",
  change: "Changer",
  changeName: "Changer le mode des agents",
  dialogTitle: (project: string) => `Mode des agents de ${project}`,
  lead:
    "Spillway ouvre une pull request sur GitHub : la branche par défaut n'est pas modifiée. Le mode change quand vous la fusionnez, pour les prochaines sessions.",
  byDefault: "(par défaut)",
  current: "(actuel)",
  requirement:
    "Sandbox ou conteneur est exigé pour un dépôt pas encore déclaré fiable sur l'environnement, et pour une tâche de niveau 5 sur une machine partagée.",
  imageLabel: "Image des agents",
  imageHelp: "Épinglée par empreinte : registre/chemin[:étiquette]@sha256:<64 caractères hexadécimaux>.",
  imageDeclared: "Image déclarée par le projet :",
  commandsWarning:
    "Ce projet déclare des commandes d'atelier (workspace.up) : elles ne sont pas lancées dans ce mode. L'environnement ne crée que les conteneurs déclarés dans workspace.containers.",
  same: "C'est le mode actuel : choisissez-en un autre.",
  noImage: "Indiquez l'image des agents pour le mode conteneur.",
  badImage: "Cette image n'est pas épinglée par empreinte.",
  submit: "Ouvrir la pull request",
  sending: "Ouverture de la pull request…",
  done: "Pull request ouverte : fusionnez-la pour changer le mode.",
  unchanged: "La branche par défaut a déjà ce mode : aucune pull request n'est nécessaire.",
  reading: "Lecture du mode sur GitHub…",
  noGithub: "Ce projet n'a pas de dépôt sur GitHub : changez le mode dans le fichier, à la main.",
  unread: "Le mode ne peut pas être changé tant que GitHub n'est pas lu.",
  link: "Lier un compte GitHub",
  waiting: "Un changement attend sa revue : fusionnez ou fermez sa pull request avant d'en demander un autre.",
  pending: (number: number) => `Pull request n° ${number} en attente de revue`,
  open: "Ouvrir la pull request sur GitHub",
  openName: (number: number) => `Ouvrir la pull request sur GitHub, n° ${number}`,
  again: "Vérifier à nouveau",
  againName: "Vérifier à nouveau le mode des agents",
};

export const mergedText = {
  remove: "Supprimer les ateliers fusionnés",
  title: (count: number) => (count > 1 ? `Supprimer ${count} ateliers fusionnés ?` : "Supprimer l'atelier fusionné ?"),
  detail:
    "L'application, ses volumes et le worktree de chacun sont supprimés. Les branches sont conservées. Un atelier qui a du travail non commité ou non fusionné est gardé.",
  heading: "Leur pull request est fusionnée :",
  confirm: (count: number) => (count > 1 ? `Supprimer ${count} ateliers` : "Supprimer 1 atelier"),
  item: (branch: string, environment: string, number: number) => `${branch} sur ${environment}, pull request n° ${number}`,
  removed: (count: number) => (count > 1 ? `${count} ateliers supprimés.` : "1 atelier supprimé."),
  kept: (count: number) => (count > 1 ? `${count} ateliers gardés` : "1 atelier gardé"),
  why: (branch: string, environment: string, reason: string) => `${branch} sur ${environment} : ${reason}`,
};

/** By code of the core. A code that is not here is shown as it is. */
export const failureText: Record<string, (subject: string | null) => string> = {
  invalid_request: () => "La demande est mal formée : vérifiez ce qui est saisi.",
  brief_too_large: () => "Le texte de départ est trop long : raccourcissez-le.",
  brief_unfinished: () => "La description du projet n'est pas terminée : revenez aux étapes précédentes.",
  nothing_decided: () => "Aucun point n'est décidé : il n'y a rien à proposer.",
  definition_changed: () => "La définition a changé sur GitHub depuis l'ouverture de cette page. Quittez, puis reprenez : vos réponses sont gardées.",
  change_pending: (request) => `Une pull request${request ? ` (${request})` : ""} change déjà la définition : fusionnez-la ou fermez-la d'abord.`,
  session_mismatch: () => "Cette action appartient à une autre session.",
  posture_violation: () => "L'atelier ne respecte pas les règles de sécurité de l'environnement : il n'est pas démarré.",
  unknown_command: () => "L'environnement ne connaît pas cette action : mettez-y Spillway à jour.",
  not_configured: () => "L'environnement n'est pas entièrement configuré pour cette action.",
  not_permitted: () => "L'environnement ne permet pas cette action.",
  busy: () => "Une autre opération est en cours. Réessayez quand elle sera finie.",
  limit_reached: () => "La limite de l'environnement est atteinte. Libérez une place, puis réessayez.",
  limit_above_ceiling: () => "Cette limite dépasse le plafond fixé par l'administrateur de la machine.",
  unknown_workspace: () => "Cet atelier n'existe plus.",
  unknown_repo: () => "Ce projet n'est pas cloné sur cet environnement.",
  unknown_worktree: () => "Ce worktree n'existe plus.",
  unknown_run: () => "Ce run n'existe plus.",
  unknown_environment: () => "Cet environnement n'est plus dans la liste.",
  invalid_branch: () => "Ce nom de branche n'est pas accepté.",
  hook_failed: () => "Une commande du projet a échoué. Les journaux de l'atelier disent pourquoi.",
  command_not_approved: () => "Les commandes du projet ne sont pas encore approuvées sur cet environnement.",
  route_in_use: () => "Cette adresse sert encore à un atelier.",
  update_refused: () => "La mise à jour a été refusée.",
  workspace_not_ready: () => "L'atelier n'est pas devenu prêt à temps. Ses journaux disent où il en est.",
  interrupted: () => "L'opération a été interrompue avant la fin.",
  worktree_dirty: () => "Le worktree contient des changements non enregistrés : validez-les ou écartez-les d'abord.",
  not_merged: () => "Sa dernière pull request n'est pas fusionnée.",
  not_all_merged: () => "Son dernier commit n'est pas celui qui a été fusionné.",
  not_on_github: () => "Son dépôt n'est pas sur GitHub.",
  worktree_in_use: () => "Ce worktree sert encore à un atelier.",
  repo_in_use: () => "Ce projet sert encore à un atelier.",
  unsupported_url: () => "Cette adresse de dépôt n'est pas acceptée.",
  deploy_key_rejected: () => "GitHub refuse la clé de déploiement de ce projet.",
  clone_failed: () => "Le dépôt n'a pas pu être cloné.",
  project_requires_newer: () => "Le projet demande une version plus récente de Spillway que celle de l'environnement.",
  runtime_error: () => "Un programme de l'environnement a échoué.",
  internal: () => "Spillway a rencontré une erreur interne.",
  unknown_task: () => "Cette tâche n'existe plus.",
  invalid_state: () => "L'état actuel ne permet pas cette action.",
  agent_inactive: () => "Cet agent n'est pas actif dans le projet.",
  unknown_level: () => "Ce niveau n'existe pas.",
  approval_required: () => "Cette tâche attend votre validation.",
  no_model: () => "Aucun modèle n'est disponible pour ce niveau.",
  too_many_attempts: () => "Le nombre d'essais permis est atteint.",
  tasks_running: () => "Des tâches de ce projet sont en cours : arrêtez-les d'abord, ou attendez qu'elles finissent.",
  project_not_assigned: () => "Ce projet n'est attribué à aucun orchestrateur.",
  unknown_project: () => "Ce projet n'est pas cloné sur cet environnement.",
  orchestrator_missing: (name) =>
    `L'orchestrateur choisi pour un nouveau projet${name ? ` (${name})` : ""} n'existe plus. Choisissez-en un autre dans la configuration.`,
  orchestrator_elsewhere: (name) =>
    `Le projet est cloné sur ce poste, que l'orchestrateur choisi${name ? ` (${name})` : ""} ne peut pas joindre.`,
  orchestrator_stopped: (name) =>
    `L'orchestrateur ${!name || name === "local" ? "de ce poste" : `de ${name}`} ne tourne pas : démarrez-le, puis confiez-lui le projet.`,
  orchestrator_failed: () => "L'orchestrateur n'a pas démarré.",
  orchestrator_not_ours: () =>
    "Cet orchestrateur n'a pas été démarré par Spillway : arrêtez-le là où vous l'avez lancé (Ctrl C dans son terminal, ou « spillway-orchestrator service remove »).",
  orchestrator_silent: (name) =>
    `${name ?? "Un environnement"} ne répond pas : il gère peut-être déjà ce projet. Réessayez quand il répond.`,
  orchestrator_unconfigured: (name) =>
    `L'orchestrateur ${name ? `de ${name}` : "choisi"} ne connaît pas encore cet environnement. Lancez « spillway orchestrator configure », puis réessayez.`,
  project_already_assigned: () => "Un autre orchestrateur a déjà ce projet.",
  journal_unavailable: () => "Le journal ne peut pas être écrit : rien n'est lancé.",
  local_data: () => "Les données de l'application sur ce poste ne peuvent pas être lues ou écrites.",
  passphrase_refused: () => "Cette phrase secrète n'ouvre pas la clé opérateur. Rien n'a été fait.",
  passphrase_required: () => "La phrase secrète de la clé opérateur est nécessaire.",
  review_changed: () =>
    "Une commande ou un fichier a changé depuis l'affichage. Rien n'a été approuvé : fermez cette fenêtre et relisez.",
  notification_failed: () => "Le système n'a pas pris la notification. Vérifiez que ce bureau en affiche.",
  operator_key: () => "La clé opérateur n'a pas pu être utilisée.",
  program_missing: (program) => `Il manque ${program ?? "un programme"} sur ce poste.`,
  program_version: (program) => `${program ?? "Un programme"} n'est pas à la même version que cette application sur ce poste.`,
  program_unsafe: (program) =>
    `${program ?? "Un programme"} se trouve dans un dossier que d'autres comptes peuvent modifier : Spillway ne l'exécute pas.`,
  release_missing: () =>
    "Cette version de Spillway n'est pas publiée : le projet ne pourrait pas l'épingler. Mettez Spillway à jour vers une version publiée.",
  release_unreachable: () => "Les versions publiées de Spillway sont injoignables. Vérifiez la connexion de ce poste, puis réessayez.",
  release_signature: () =>
    "La version publiée ne peut pas être vérifiée : sa signature ou ses sommes de contrôle ne correspondent pas. Rien n'en est installé.",
  release_no_program: () => "La version publiée ne contient pas ce programme pour ce système.",
  binary_checksum_mismatch: (file) =>
    file
      ? `Le fichier ${file} n'est pas le spillway-project de la version publiée : il n'a pas été lancé. S'il vient d'un essai ou d'une version compilée à la main, supprimez-le, puis réessayez : il sera téléchargé à nouveau. Sinon, signalez-le.`
      : "Le spillway-project téléchargé n'est pas celui de la version publiée : il a été supprimé sans être lancé. Réessayez, et signalez-le si l'échec revient.",
  path_conflict: (files) =>
    `Le dépôt a déjà autre chose là où Spillway met ses fichiers${files ? ` : ${files}` : ""}. Déplacez-le dans le dépôt, puis réessayez.`,
  submodule_present: (path) =>
    `Le dépôt contient encore l'ancien sous-module Spillway${path ? ` (${path})` : ""}. Retirez-le du dépôt, puis réessayez.`,
  io_error: (file) =>
    `Spillway n'a pas pu lire ou écrire ${file ?? "un fichier"} sur ce poste. Vérifiez les droits de votre compte et la place sur le disque, puis réessayez.`,
  git_key_missing: () =>
    "Ce poste n'a pas encore de clé SSH. Spillway peut la créer, puis vous guider pour l'ajouter à GitHub.",
  git_key_locked: () => "La clé SSH de ce poste est protégée par une phrase secrète. Saisissez-la pour continuer.",
  git_key_no_public: (file) =>
    `Le fichier ${file ?? "de la clé"} existe déjà, mais sa clé publique manque. Spillway ne remplace pas ce fichier : il peut en retrouver la clé publique.`,
  key_exists: (file) => `Le fichier ${file ?? "de la clé"} existe déjà : Spillway ne le remplace pas.`,
  key_passphrase: () => "Cette phrase n'ouvre pas la clé.",
  key_not_written: (place) =>
    `Rien n'a pu être écrit dans ${place ?? "le dossier .ssh"} : vérifiez que votre compte en a le droit. Aucun fichier n'a été modifié.`,
  key_no_passphrase: () =>
    "Sur ce poste, Spillway ne peut pas donner de phrase secrète à OpenSSH. Mettez OpenSSH à jour, puis réessayez.",
  github_unreachable: () => "GitHub est injoignable. Vérifiez la connexion de ce poste, puis réessayez.",
  github_link_lost: () =>
    "GitHub n'accepte plus le lien avec votre compte. Déliez le compte, puis liez-le à nouveau.",
  keychain_missing: () =>
    "Aucun trousseau ne garde les secrets dans cette session : le jeton GitHub n'aurait pas d'endroit sûr. Sous Linux, installez secret-tool et un trousseau, comme GNOME Keyring ou KWallet, rouvrez votre session, puis réessayez.",
  keychain_unavailable: () =>
    "Le trousseau de ce poste est verrouillé ou ne répond pas : Spillway ne peut pas y garder ni y lire le jeton GitHub. Déverrouillez-le, puis réessayez.",
  no_github_app: () => "Aucune app GitHub n'est enregistrée sur ce poste.",
  unknown_client_id: () => "GitHub ne connaît pas ce Client ID. Copiez la ligne « Client ID », pas « App ID ».",
  device_flow_disabled: () =>
    "Device Flow n'est pas activé sur cette app. Cochez « Enable Device Flow » sur sa page General, enregistrez, puis vérifiez à nouveau.",
  link_refused: () => "L'autorisation a été refusée sur GitHub. Réessayez, puis choisissez « Authorize ».",
  code_expired: () => "Le code a expiré. Réessayez pour en recevoir un nouveau.",
  git_key_refused: () => "GitHub refuse la clé SSH de ce poste. Ajoutez-la à votre compte, puis vérifiez à nouveau.",
  git_host_unknown: () => "Ce poste ne connaît pas encore les clés d'identité de GitHub. Spillway peut les lire chez GitHub et les enregistrer.",
  git_host_changed: () =>
    "Le serveur qui répond à la place de GitHub n'a pas la clé que ce poste connaît. Par prudence, Spillway s'arrête : vérifiez le réseau et le fichier known_hosts de ce poste.",
  definition_missing: () =>
    "La branche par défaut n'a pas de .spillway/project.toml, ou votre app n'a pas accès à ce dépôt.",
  definition_refused: () => "La définition du projet (.spillway/project.toml) est refusée.",
  pull_request_failed: () =>
    "La branche est poussée, mais sa pull request n'a pas pu être ouverte. Ouvrez-la sur GitHub, ou réessayez.",
  git_identity_missing: () =>
    "Git n'a pas votre nom ou votre adresse e-mail pour les commits faits depuis ce poste. Le nom vient de SPILLWAY_OPERATOR dans environment.conf, ou de user.name dans Git. L'adresse s'enregistre sur la page de l'environnement local.",
  git_commit_failed: () =>
    "Git n'a pas pu enregistrer le changement sur ce poste : rien n'est envoyé à GitHub. Vérifiez votre nom et votre adresse dans Git (user.name, user.email), puis réessayez.",
  git_failed: () => "Git ne joint pas GitHub depuis ce poste. Vérifiez la connexion, puis réessayez.",
  app_not_installed: (account) => `Votre app GitHub n'est pas installée sur ${account ?? "ce compte"}.`,
  app_cannot_create: () =>
    "Votre app n'a pas la permission « Repository creation » en écriture. Ajoutez-la, puis acceptez-la sur GitHub.",
  repository_exists: (repository) =>
    `${repository ?? "Ce dépôt"} existe déjà sur GitHub. Choisissez un autre nom, ou liez ce dépôt.`,
  repository_hidden: () => "Votre app n'a pas accès à ce dépôt, ou il n'existe pas. Ajoutez-le à son installation.",
  repository_not_administered: () => "Vous n'administrez pas ce dépôt : il faut ce droit pour y ajouter une clé de déploiement.",
  branch_protected: () =>
    "La branche par défaut est protégée : Spillway ne peut pas y ajouter son dossier. Autorisez votre compte à y pousser, puis réessayez.",
  key_read_only: () =>
    "La clé est ajoutée, mais en lecture seule. Supprimez-la sur GitHub, puis ajoutez-la avec « Allow write access ».",
  environment_full: () => "Cet environnement n'a plus d'emplacement libre : le premier atelier ne pourrait pas démarrer.",
  github_not_linked: () => "Aucun compte GitHub n'est lié.",
  no_access: () => "GitHub ne montre pas ce dépôt à votre app. Ajoutez-le à son installation.",
  project_managed: (environment) =>
    `L'orchestrateur ${environment === "local" ? "de ce poste" : `de ${environment}`} gère ce projet : retirez-le-lui d'abord.`,
  overlay_too_large: () => "Ces consignes dépassent 32 Ko : raccourcissez-les.",
  overlay_hidden: (line) => `${line ? `La ligne ${line}` : "Une ligne"} contient un caractère invisible, que la revue ne montrerait pas : retirez-le.`,
  overlay_secret: (line) => `${line ? `La ligne ${line}` : "Une ligne"} ressemble à un secret : retirez-le, ce texte part dans le dépôt.`,
  overlay_changed: () => "Ces consignes ont changé sur GitHub depuis l'ouverture de cette fenêtre. Copiez votre texte, fermez, puis rouvrez pour partir de la version actuelle.",
  overlay_elsewhere: () => "Le projet range ces consignes dans un autre fichier : modifiez-le à la main.",
  review_job_refused: () => "Un de ces jobs ne peut plus être exigé : la CI de la branche par défaut a changé. Relisez la CI, puis choisissez à nouveau.",
  /** Several environments are separated by commas. */
  half_moved: (environments) =>
    `Le déplacement s'est arrêté en chemin. Retour en arrière impossible sur : ${environments ?? "un environnement"}. Le projet y a déjà son nouveau groupe.`,
  unreachable: () => "La machine ne répond pas. Vérifiez qu'elle est allumée et que ce poste est sur le même réseau privé, puis réessayez.",
  ssh_missing: () => "Le programme ssh manque sur ce poste. Installez le client OpenSSH, puis réessayez.",
  ssh_config: () => "ssh ne sait pas où mène cette adresse. Vérifiez le fichier ~/.ssh/config de ce poste.",
  ssh_key_refused: () =>
    "La machine répond, mais refuse la clé SSH de ce poste. Vérifiez l'utilisateur, et que votre clé publique est autorisée pour ce compte.",
  host_key_changed: () =>
    "La machine présente une autre clé que celle confirmée à son ajout. Par prudence, Spillway ne s'y connecte pas. Si ce changement est voulu, retirez l'environnement, puis ajoutez-le à nouveau.",
  server_unknown: () => "Aucune machine ne porte ce nom. Vérifiez l'adresse, ou l'alias dans ~/.ssh/config.",
  spillway_env_missing: () =>
    "La machine répond, mais spillway-env n'y est pas installé pour ce compte. Installez Spillway sur la machine, puis réessayez.",
  not_installed: () => "spillway-env n'est pas installé sur ce poste.",
  legacy_spillway_env: () =>
    "La machine répond avec l'ancien outil spillway-env, que cette application ne sait pas piloter. Migrez-la vers la version actuelle, puis réessayez.",
  unexpected_answer: () => "La machine répond, mais pas comme spillway-env. Vérifiez ce qui y est installé.",
  name_taken: () => "Ce nom est déjà utilisé.",
  values_differ: () =>
    "Les environnements ne sont plus d'accord sur le contexte partagé de ce groupe : rien n'est récupéré. Choisissez d'abord la bonne version.",
  no_environment: () => "Aucun environnement n'a le rôle dev : le groupe ne peut être enregistré nulle part.",
  fingerprint_changed: () =>
    "La machine présente maintenant une autre clé que celle confirmée : rien n'est ajouté. Vérifiez la nouvelle empreinte avant de la confirmer.",
  incompatible_contract: () => "L'environnement et cette application n'ont pas de version commune : mettez à jour le plus ancien des deux.",
};

/** Of this workstation only: elsewhere, it is `spillway_env_missing`. */
const notInstalled =
  "spillway-env n'est pas installé sur ce poste : il n'accueille ni projet ni atelier. Utilisez un environnement distant, ou installez-le ici si le poste est sous Linux.";
/** Why an environment cannot be used, by its state. */
export const statusReason: Record<Exclude<EnvironmentStatus, "ok">, string> = {
  stale: "Pas de réponse, ou connexion refusée.",
  absent: notInstalled,
  incompatible: "Sa version et celle de cette application ne se comprennent pas : mettez à jour la plus ancienne.",
  error: "La machine répond, mais refuse de donner son état.",
  unconfirmed: "Sa clé d'hôte n'est pas confirmée. Ajoutez la machine avec « Ajouter un environnement » pour l'utiliser.",
};

/** Why an environment cannot be used, where the words of a refused action would not do. */
export const environmentText: Record<string, string> = {
  unreachable: statusReason.stale,
  not_installed: notInstalled,
  not_configured: "La machine répond, mais Spillway n'y est pas encore configuré.",
};

/** What a failed check means. */
export const checkFailure: Record<Check["id"], string> = {
  settings: "Les réglages de la machine sont incomplets ou invalides.",
  engine: "Le moteur de conteneurs ne répond pas comme prévu : les ateliers ne peuvent pas démarrer.",
  proxy: "Le proxy ne fonctionne pas : les adresses des ateliers ne s'ouvrent pas.",
  identity: "L'identité Git de l'opérateur est absente ou incomplète.",
  runner: "Le runner de cet environnement n'est pas utilisable.",
  queue: "Sa file de runs ne peut pas être lue : elle n'est pas préparée sur cette machine.",
  isolation: "Les agents ne sont pas isolés comme prévu.",
  metrics: "Le relevé des mesures ne tourne pas.",
  approvals: "Les approbations de l'opérateur ne peuvent pas être lues : aucune commande de projet ne peut s'exécuter.",
};

/** The warnings of an environment, by code. */
export const warningText: Record<string, string> = {
  isolation_mixed: "Tous les agents de cet environnement n'ont pas le même mode d'isolation.",
};

export const projectFormText = {
  createTitle: "Créer un projet",
  linkTitle: "Lier un dépôt existant",
  createLead:
    "Spillway crée le dépôt sur GitHub, y ajoute le dossier .spillway/ de départ, le clone sur un environnement et démarre un premier atelier.",
  linkLead:
    "Spillway lie un dépôt GitHub existant, ajoute .spillway/ s'il manque, le clone sur un environnement et démarre un premier atelier.",
  accountTitle: "Compte GitHub requis.",
  accountDetail: "Pour créer ou lier un dépôt, liez d'abord votre compte. Le jeton reste sur ce poste.",
  step: {
    what: "Le dépôt",
    where: "Cloner sur quel environnement ?",
    checks: "Vérifications avant de commencer",
  },
  chooseRepository: "Dépôt GitHub à lier",
  name: "Nom du projet",
  nameHint: "Lettres minuscules, chiffres et tirets. Devient le nom du dépôt GitHub.",
  badName: "Saisissez un nom fait de lettres minuscules, de chiffres et de tirets, qui ne commence pas par un tiret.",
  noRepository: "Choisissez un dépôt dans la liste.",
  noEnvironment: "Aucun environnement ne peut recevoir ce projet pour l'instant.",
  environmentGone: (name: string) =>
    `L'environnement choisi, ${name}, ne peut plus recevoir ce projet : il ne répond plus ou sa limite est atteinte. Choisissez-en un autre, ou attendez.`,
  owner: "Propriétaire",
  ownerOption: (account: string, organization: boolean) => `${account} (${organization ? "organisation" : "votre compte"})`,
  visibility: {
    private: { name: "Privé (recommandé)", about: "Seuls vous et vos agents voyez le code." },
    public: { name: "Public", about: "Tout le monde voit le code et son historique." },
  },
  publicWarning:
    "Tout ce qui sera poussé sera visible de tous, y compris les secrets oubliés dans l'historique. Vérifiez qu'aucun secret n'est versionné.",
  silent: "Ne répond pas, ou sa version n'est pas compatible.",
  full: (used: number, limit: number) => `Limite atteinte (${used}/${limit}) : le premier atelier ne pourrait pas démarrer.`,
  slots: (used: number, limit: number) => `${used}/${limit} ateliers`,
  nothingYet: "Rien n'est encore créé sur GitHub.",
  nothingYetExisting: "Rien n'est encore changé dans le dépôt.",
  back: "Retour",
  next: "Continuer",
  again: "Vérifier à nouveau",
  create: "Créer le dépôt",
  deploy: "Lancer le déploiement",
  creating: "Dernière vérification, puis création du dépôt…",
  starting: "Préparation du déploiement…",
};

/** « 1 point reste à décider », « 3 points restent à décider ». */
const pointsLeft = (count: number) => `${count} ${count > 1 ? "points restent" : "point reste"} à décider`;

/** A project described with a brief: its idea, the prompt and the answer of a model, its points. */
export const briefText = {
  steps: {
    idea: "Votre idée",
    prompt: "Prompt pour le modèle",
    answer: "Réponse du modèle",
    points: "Points à décider",
    agents: "Agents déduits",
  },
  titles: {
    idea: "Décrivez votre projet",
    prompt: "Donnez ce prompt à un modèle",
    answer: "Collez la réponse du modèle",
    points: "Décidez ce qui reste ouvert",
    agents: "Voici vos agents",
  },
  title: (repository: string) => `Description de ${repository}`,
  unknown: "Cette adresse ne désigne aucun dépôt.",
  past: "Faite",
  opening: "Lecture de la définition…",
  keeping: "Enregistrement sur ce poste…",
  describe: "Décrire le projet",
  complete: "Compléter la définition",

  ideaLead:
    "Décrivez ce que fait le projet, pour qui, et ce que vous avez déjà choisi. Le modèle ne devine pas le reste : il vous posera des questions.",
  idea: "Texte de départ",
  ideaHint: (isPublic: boolean) =>
    `N'y mettez aucun secret : ce texte est gardé dans le dépôt${isPublic ? ", qui est public" : ""}, et vous le donnerez à un modèle.`,
  noIdea: "Écrivez quelques lignes, ou passez cette étape.",
  suspicious: (lines: number[]) =>
    lines.length > 1
      ? `Les lignes ${lines.join(", ")} ressemblent à un secret. Retirez-le avant de continuer.`
      : `La ligne ${lines[0]} ressemble à un secret. Retirez-le avant de continuer.`,
  skip: "Passer, je le ferai plus tard",
  skipDetail: "Passer crée le dépôt tout de suite, sans définition.",

  promptLead: "Donnez ce prompt au modèle de votre choix, dans son interface habituelle. Spillway n'appelle aucun modèle ici.",
  copyPrompt: "Copier le prompt et votre texte",
  copyAgain: "Copier à nouveau",
  copied: "Copié. Collez-le dans une nouvelle conversation, puis revenez avec la réponse.",
  haveAnswer: "J'ai la réponse du modèle",
  copyFailed: "La copie a échoué : ouvrez le texte ci-dessous, sélectionnez-le et copiez-le.",
  seeCopied: "Voir ce qui est copié",
  copiedName: "Prompt et texte de départ",

  answerLead: "Collez toute la réponse. Spillway la vérifie et ne lance rien de ce qu'elle contient.",
  newAnswer: "Nouvelle réponse du modèle",
  answerHint: "Un objet JSON, avec ou sans bloc de code autour.",
  noAnswerPasted: "Collez d'abord la réponse du modèle.",
  check: "Vérifier la réponse",
  checking: "Vérification de la réponse…",
  toCorrect: (count: number) =>
    `${count} ${count > 1 ? "points" : "point"} à corriger. Renvoyez ce message au modèle, puis collez sa nouvelle réponse.`,
  copyCorrection: "Copier le message de correction",
  correctionCopied: "Message de correction copié.",
  seeCorrection: "Voir le message",
  correctionName: "Message de correction",
  valid: (count: number) => `Réponse valide. ${count ? `${pointsLeft(count)} par vous.` : "Rien ne reste à décider."}`,

  pointsLead: "Le modèle ne savait pas répondre à ces points. Ce que vous laissez pour plus tard reste signalé sur la fiche du projet.",
  noPoint: "Aucun point ne reste ouvert.",
  yourAnswer: "Votre réponse",
  later: "Décider plus tard",
  noAnswer: "Répondez, ou cochez « Décider plus tard ».",
  refused: {
    unfinished_quote: "Il manque un guillemet fermant.",
    shell_syntax: "La commande est lancée sans shell : « && », « | », « > », « $VAR » ou « VAR=valeur » devant la commande n'y marchent pas. Mettez-les dans un script du projet.",
    not_valid: "Cette valeur n'est pas acceptée ici.",
    secret_suspected: "Cette réponse ressemble à un secret. Retirez-le.",
    gone: "Ce point n'est plus ouvert.",
  } satisfies Record<BriefReading["refused"][number]["why"], string>,

  agentsLead: (active: number, all: number) =>
    `${active} ${active > 1 ? "agents seront actifs" : "agent sera actif"} sur ${all}. Spillway les déduit de la définition, avec des règles fixes : le modèle ne les choisit pas.`,
  agentColumns: ["Agent", "État", "Pourquoi"],
  commands: "Commandes déclarées",
  commandsDetail: "Aucune n'a été lancée. La première exécution demandera votre accord.",
  left: pointsLeft,
  leftDetail: "La définition reste un brouillon. Vous la compléterez depuis la fiche du projet.",
  leftDetailExisting: "La définition reste un brouillon. Vous pourrez la compléter encore.",
  nothingYet: "Rien n'est encore créé sur GitHub. Le dépôt recevra la définition et votre texte de départ dans .spillway/.",
  byPullRequest: "La définition change dans le dépôt : Spillway ouvre une pull request, que vous relisez.",
  propose: "Ouvrir la pull request",
  proposing: "Ouverture de la pull request…",
  proposed: "Pull request ouverte : relisez la définition sur GitHub.",

  kept: "Vos réponses sont gardées sur ce poste.",
  keptCreation: (repository: string) => `La création de ${repository} est gardée sur ce poste.`,
  notKept: "Ce qui ressemble à un secret, ou n'a pas pu être enregistré, n'est pas gardé.",
  paused: (repository: string) => `Création de ${repository} en pause`,
  pausedDetail: (step: number) => {
    const names = Object.values(briefText.steps);
    return `Étape ${step} sur ${names.length} : ${names[step - 1]?.toLowerCase()}. Rien n'est encore créé sur GitHub.`;
  },
  resume: "Reprendre",
  resumeName: (repository: string) => `Reprendre la création de ${repository}`,
  drop: "Abandonner",
  dropName: (repository: string) => `Abandonner la création de ${repository}`,
  dropTitle: (repository: string) => `Abandonner la création de ${repository} ?`,
  dropDetail: "Votre texte et la réponse du modèle seront effacés de ce poste. Rien n'a été créé sur GitHub.",
  dropped: "Création abandonnée.",

  toWrite: "Définition à écrire",
  toWriteDetail: "Le projet n'a pas de définition. Décrivez-le pour activer les bons agents.",
  draftDetail: "La définition du projet est encore un brouillon.",
};

const LIST = "Séparez-les par des virgules, le plus important d'abord.";
const RUN = "Elle ne s'exécutera jamais sans votre accord.";
/** The fields a model leaves open most often. */
const pointTexts: Record<string, { label: string; why: string; example?: string }> = {
  "/languages": { label: "Quels langages le projet utilise-t-il ?", why: LIST, example: "TypeScript, Python" },
  "/project/surfaces": {
    label: "Le projet a-t-il une interface, un service, une bibliothèque ou une ligne de commande ?",
    why: "Spillway en déduit les agents. Valeurs : ui, service, library, cli.",
    example: "ui, service",
  },
  "/workspace/up": { label: "Quelle commande lance l'application ?", why: `Elle démarre chaque atelier. ${RUN}`, example: "pnpm dev" },
  "/workspace/down": { label: "Quelle commande arrête l'application ?", why: RUN },
  "/runs/prepare": { label: "Quelle commande prépare le projet avant un run ?", why: RUN, example: "pnpm install" },
  "/tests/unit/tool": { label: "Quel outil pour les tests unitaires ?", why: "Son nom suffit.", example: "Vitest" },
  "/tests/unit/command": { label: "Quelle commande lance les tests unitaires ?", why: RUN, example: "pnpm test" },
  "/tests/e2e/tool": { label: "Quel outil pour les tests de bout en bout ?", why: "Son nom suffit.", example: "Playwright" },
  "/tests/e2e/command": { label: "Quelle commande lance les tests de bout en bout ?", why: RUN, example: "pnpm test:e2e" },
};
/** What a point asks. The words of the model are quoted as its own. */
export function pointText({ key, kind, question }: BriefPoint): { label: string; why: string; example?: string } {
  if (kind === "question")
    return { label: question ?? "", why: "Question posée par le modèle. Votre réponse est ajoutée à la fin de votre texte de départ." };
  const known = pointTexts[key] ?? {
    label: `Quelle valeur pour ${key} ?`,
    why: kind === "list" ? LIST : kind === "command" ? RUN : "Champ de la définition du projet.",
  };
  return question ? { ...known, why: `${known.why} Le modèle demande : « ${question} »` } : known;
}

/** What a declared command is for, by the pointer of its field. */
export const commandName = (key: string): string =>
  ({
    "/workspace/up": "Lancer un atelier",
    "/workspace/down": "Arrêter un atelier",
    "/runs/prepare": "Préparer un run",
    "/tests/unit/command": "Tests unitaires",
    "/tests/e2e/command": "Tests de bout en bout",
  })[key] ?? key;

/** What is wrong with the answer of a model, by code, then by field for the most common ones. */
export function briefProblem(code: string, pointer: string): string {
  const fields: Record<string, string> = {
    "/schema_version": "Le numéro de version du format n'est pas le bon.",
    "/project": "Le projet n'est pas décrit comme attendu.",
    "/project/name": "Lettres, chiffres et tirets.",
    "/project/surfaces": "Valeurs possibles : ui, service, library, cli.",
    "/languages": "Une liste de noms est attendue.",
  };
  const codes: Record<string, string> = {
    definition_parse_error: "La réponse n'est pas un objet JSON seul. Il reste peut-être du texte autour.",
    definition_too_large: "La réponse est trop longue.",
    definition_too_deep: "La réponse a trop de niveaux imbriqués.",
    unknown_agent: "Cet agent n'existe pas dans Spillway.",
    unknown_convention: "Cette convention n'existe pas dans Spillway.",
    secret_suspected: "Cette valeur ressemble à un secret. Il n'est pas gardé.",
  };
  return codes[code] ?? fields[pointer] ?? "Cette valeur ne respecte pas le format attendu.";
}

const passedText: Record<Preflight, Record<Passed, string>> = {
  tools: { good: "git, ssh et spillway-project répondent.", unsure: "", not_needed: "Inutiles : le dépôt a déjà le dossier .spillway/." },
  release: {
    good: "Publiée, signature vérifiée.",
    unsure: "Publiée. Sa signature n'est pas vérifiée : ce poste n'a pas la clé de publication.",
    not_needed: "Inutile : le dépôt épingle déjà une version.",
  },
  git: { good: "GitHub accepte la clé SSH de ce poste.", unsure: "", not_needed: "Inutile : ce poste n'a rien à pousser." },
  permission: {
    good: "Votre app a la permission, et le nom est libre.",
    unsure: "Le nom est libre. GitHub ne dit qu'à la création si votre app en a la permission.",
    not_needed: "",
  },
  environment: { good: "Joignable, avec un emplacement libre.", unsure: "", not_needed: "" },
};

export const checksText = {
  mark: { good: "✓", failed: "", waiting: "○", running: "" },
  state: { good: "correct", failed: "à corriger", waiting: "en attente", running: "en cours" },
  name: (check: Preflight, wanted: Wanted, environment: string) =>
    ({
      tools: "Outils de ce poste",
      release: "Version de Spillway à épingler",
      git: "Accès Git à GitHub",
      permission: "repository" in wanted ? "Accès au dépôt" : "Création de dépôt",
      environment: `Environnement ${environment}`,
    })[check],
  passed: (check: Preflight, passed: Passed, wanted: Wanted) =>
    check === "permission" && "repository" in wanted
      ? "Votre app voit le dépôt, et vous l'administrez."
      : passedText[check][passed],
  running: "Vérification en cours…",
  ready: "Tout est prêt.",
  repairing: "En cours…",
  thenCheck: "Une fois fait sur GitHub, vérifiez à nouveau.",
  noKey: "La clé que Git montre à GitHub n'est pas dans le dossier .ssh de ce poste : copiez-la depuis l'outil qui la garde.",
  createKey: "Créer une clé SSH",
  openKey: "Saisir la phrase secrète",
  recoverKey: "Retrouver la clé publique",
  install: (program: string) => `Installer ${program}`,
  versions: "Voir les versions",
  trust: "Enregistrer les clés de GitHub",
  identity: "Ouvrir l'environnement local",
  copyKey: "Copier la clé et ouvrir GitHub",
  installations: "Ouvrir la page de l'app",
  permissions: "Ouvrir les permissions de l'app",
  link: "Lier ce dépôt",
};

export const pullRequestState: Record<string, string> = {
  open: "Ouverte",
  merged: "Fusionnée",
  closed: "Fermée sans fusion",
};

/** The branch of a workspace, its page on GitHub and its pull request. */
export const branchText = {
  title: "Pull request",
  loading: "Lecture de la branche et de GitHub…",
  unknown: "L'état de la branche n'a pas pu être lu.",
  none: "Aucune pull request pour cette branche.",
  ahead: (commits: number, base: string) => `${plural(commits, "commit", "commits")} de plus que ${base}.`,
  pushed: "La branche est déjà sur GitHub.",
  behind: "La branche n'est pas à jour sur GitHub : Spillway l'enverra.",
  notPushed: "La branche n'est pas encore sur GitHub : Spillway l'enverra.",
  notRead: "GitHub n'a pas dit si cette branche a déjà une pull request : si elle existe, Spillway la retrouvera.",
  onBase: (base: string) => `Cet atelier travaille sur ${base} : une pull request part d'une autre branche.`,
  wentOn: "Ce travail est dans la branche principale, mais la branche a changé depuis.",
  moved: "La branche a changé depuis l'ouverture du récapitulatif. Rien n'a été envoyé.",
  checkFailed:
    "Le contrôle avant envoi du dépôt a échoué. Rien n'a été envoyé. Corrigez ce point dans l'atelier et commitez-le, puis relisez le récapitulatif.",
  uncommitted: (files: number | null) =>
    files === null
      ? "Git n'a pas pu dire si tout est commité : ce qui ne l'est pas ne partira pas."
      : files === 1
        ? "1 fichier non commité ne partira pas."
        : `${files} fichiers non commités ne partiront pas.`,
  workflows: (changed: boolean | null) =>
    changed
      ? "Cette branche modifie les workflows GitHub (.github/workflows). Ils peuvent se lancer dès l'envoi, avec les secrets du dépôt : relisez-les avant."
      : "Spillway n'a pas pu vérifier si cette branche modifie les workflows GitHub (.github/workflows). Ils peuvent se lancer dès l'envoi, avec les secrets du dépôt.",
  create: "Créer une pull request…",
  nothing: (base: string) => `Rien à proposer : aucun commit de plus que ${base}.`,
  commitFirst: "Commitez d'abord votre travail dans l'atelier.",
  byTask: "Une tâche travaille dans cet atelier : c'est elle qui publiera ce travail, une fois relu.",
  unread: (names: string) =>
    `Les tâches de ${names} n'ont pas pu être toutes lues : l'une d'elles travaille peut-être dans cet atelier.`,
  seeTask: "Voir la tâche",
  dialogTitle: "Créer la pull request ?",
  leadPushed: "La branche est déjà sur GitHub. Spillway ouvre sa pull request.",
  submit: "Créer la pull request",
  commit: "Dernier commit",
  unreviewed: "Aucune : aucune tâche n'a fait relire ce commit",
  running: "Création de la pull request",
  stopped: "La pull request n'est pas créée",
  verify: "Contrôler les fichiers gérés par Spillway",
  permission: "Donnez-lui la permission sur GitHub, ou créez la pull request vous-même : la branche y est déjà.",
  permissions: "Régler les permissions",
  compare: "Créer sur GitHub",
  state: { draft: "Brouillon", open: "Ouverte", merged: "Fusionnée", closed: "Fermée" },
  detail: {
    draft: "Elle n'est pas encore prête à être relue. Sortez-la du brouillon sur GitHub.",
    open: "Relisez-la et fusionnez-la sur GitHub : Spillway ne fusionne jamais.",
    merged: "Ce travail est dans la branche principale : l'atelier ne sert plus. La branche reste.",
    closed: "Elle a été fermée sans être fusionnée. Vous pouvez la rouvrir sur GitHub, ou en créer une autre.",
  },
  keeps: (files: number) =>
    `${files === 1 ? "1 fichier non commité" : `${files} fichiers non commités`} dans l'atelier : commitez avant de le supprimer.`,
  column: "Pull request",
  notThere: "(pas encore sur GitHub)",
  gone: "(supprimée de GitHub)",
  noRequest: "Aucune",
};

/** Publishing the reviewed work of a task. */
export const publishText = {
  badge: { ready: "À publier", open: "PR ouverte", closed: "PR fermée sans fusion" },
  issue: (title: string) => `À publier : ${title}`,
  issueDetail: (project: string) => `${project} · travail relu et accepté, pas encore sur GitHub.`,
  decide: (title: string) => `À décider : ${title}`,
  decideDetail: (project: string, number: number) => `${project} · PR #${number} fermée sans fusion.`,
  place: (environment: string | null) =>
    environment === "local" ? "ce poste" : (environment ?? "son environnement"),
  readyTitle: "Travail relu et accepté",
  ready: (place: string) => `Il n'existe encore que sur ${place}. Publiez-le pour ouvrir une pull request.`,
  open: "Publier…",
  dialogTitle: "Publier cette tâche ?",
  dialogLead: "Spillway envoie la branche sur GitHub et ouvre une pull request.",
  title: "Titre de la pull request",
  titleMissing: "Donnez un titre à la pull request.",
  submit: "Publier",
  loading: "Lecture de ce qui sera envoyé…",
  repository: "Dépôt",
  branch: "Branche",
  into: "vers",
  content: "Contenu",
  contentOf: (commits: number, files: number, added: number, removed: number) =>
    `${plural(commits, "commit", "commits")}, ${plural(files, "fichier", "fichiers")} (+${added} −${removed})`,
  contentUnknown: "Inconnu : l'environnement ne donne pas le détail du commit relu.",
  commit: "Commit relu",
  reviews: "Relectures",
  accepted: "Code et sécurité acceptées",
  from: "Envoyé depuis ce poste, avec votre compte GitHub. Spillway ne fusionne jamais.",
  public: "Ce dépôt est public : tout le monde verra ce code.",
  visibilityUnknown: "GitHub n'a pas dit si ce dépôt est public : vérifiez-le avant d'envoyer.",
  unsigned:
    "Ce poste n'a pas la clé de publication de Spillway : si le projet épingle une autre version, elle fera le contrôle avant envoi sans que sa signature soit vérifiée.",
  running: "Publication en cours",
  stopped: "La publication s'est arrêtée",
  step: (step: PublicationStep, place: string) =>
    ({
      fetch: `Récupérer la branche depuis ${place}`,
      verify: "Vérifier que c'est bien le travail relu",
      push: "Envoyer la branche sur GitHub",
      pull_request: "Ouvrir la pull request",
    })[step],
  mark: { good: "✓", failed: "", waiting: "○", running: "" },
  state: { good: "fait", failed: "échec", waiting: "à faire", running: "en cours" },
  nothingSent: "Rien n'a été envoyé.",
  branchSent: "La branche est sur GitHub, mais la pull request n'est pas ouverte.",
  moved: "La branche a changé depuis la relecture. Rien n'a été envoyé.",
  checkFailed:
    "Le contrôle avant envoi du dépôt a échoué. Rien n'a été envoyé. Corrigez ce point dans l'atelier, puis faites relire le nouveau travail.",
  outdated: "Un autre commit a été relu depuis l'ouverture du récapitulatif. Rien n'a été envoyé.",
  checkUnavailable:
    "Le contrôle avant envoi n'a pas pu tourner : ce poste n'a pas pu installer ou lancer la version de Spillway que le projet épingle.",
  notRecorded: (number: string | null) =>
    `La pull request${number ? ` #${number}` : ""} est ouverte, mais l'orchestrateur n'a pas pu le noter.`,
  unreachable: "GitHub est injoignable.",
  forbidden: "Votre app n'a pas la permission « Pull requests » en écriture, ou pas d'accès à ce dépôt.",
  pushRefused: "GitHub a refusé la branche.",
  fetchFailed: "La branche n'a pas pu être récupérée sur son environnement.",
  pullRequestRefused: "GitHub a refusé la pull request.",
  unknown: "Une erreur inattendue est survenue.",
  checkOutput: "Sortie du contrôle",
  output: "Détail technique",
  reviewAgain: "Demander une nouvelle relecture",
  reviewAsked: "Nouvelle relecture demandée. La tâche redeviendra publiable si elle est acceptée.",
  retry: "Réessayer",
  recapAgain: "Relire le récapitulatif",
  opened: (number: number) => `Pull request #${number} ouverte.`,
  openTitle: (number: number) => `Pull request #${number} ouverte`,
  openDetail:
    "Relisez-la et fusionnez-la sur GitHub. Une fois fusionnée, la tâche se termine et son atelier est supprimé, sauf s'il contient du travail non commité.",
  link: "Ouvrir la pull request",
  check: "Vérifier maintenant",
  checking: "Vérification sur GitHub…",
  stillOpen: (time: string) => `Vérifiée à ${time} : toujours ouverte.`,
  merged: (number: number) => `Pull request #${number} fusionnée : la tâche est terminée.`,
  closedTitle: (number: number) => `Pull request #${number} fermée sans fusion`,
  closedDetail: "Spillway ne sait pas ce que cela veut dire pour ce travail. C'est à vous de décider.",
  finish: "Marquer comme terminée",
  finished: "Tâche terminée.",
  reopen: "Vous pouvez aussi rouvrir la pull request sur GitHub.",
};
