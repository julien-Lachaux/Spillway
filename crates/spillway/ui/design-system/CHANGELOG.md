# Changelog of the design system

The design system has its own version, written in `spillway.tokens.json` and independent of
Spillway's. Major: a token or a component removed or renamed. Minor: one added. Patch: one adjusted.
Each component has its own version too (`components.json`), and a line here for each:
`- <component> <version>: <what changed>`. CI refuses a change without its version and its entry.

## 1.1.1

The help of the documentation opens beside a guided step. No token changes.

- Steps 1.0.1: a guided step opens its help beside it, and its content scrolls in `.guided-scroll`.
- HelpPanel 1.0.1: `prefix` keeps the ids of two panels apart.

## 1.1.0

The components are described and versioned, and Storybook shows them with the brand guide. Each token
says what it is for in French too. The line height of `kpi` is the 1.2 that the application draws.

- Button 1.0.0: first version.
- Field 1.0.0: first version.
- Pill 1.0.0: first version.
- Meter 1.0.0: first version.
- Card 1.0.0: first version.
- Banner 1.0.0: first version.
- Tabs 1.0.0: first version.
- NavItem 1.0.0: first version.
- Toast 1.0.0: first version.
- Table 1.0.0: first version.
- Steps 1.0.0: first version.
- EmptyState 1.0.0: first version, not used by a screen yet.
- Dialog 1.0.0: first version.
- CommandPalette 1.0.0: first version.
- HelpPanel 1.0.0: first version.

## 1.0.0

First version kept in the repository: the colours, fonts, text styles, spacings, sizes, radii and
halos of the brand, as the application already shows them.
