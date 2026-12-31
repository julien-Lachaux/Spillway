# Changelog of the design system

The design system has its own version, written in `spillway.tokens.json` and independent of
Spillway's. Major: a token or a component removed or renamed. Minor: one added. Patch: one adjusted.
Each component has its own version too (`components.json`), and a line here for each:
`- <component> <version>: <what changed>`. CI refuses a change without its version and its entry.

## 1.12.3

No token changes.

- Button 1.2.2: a deletion asks for its confirmation at one click, without a long press.
- Table 1.1.1: so does the deletion of its row menu.

## 1.12.2

No token changes.

- Button 1.2.1: what an action says once done may depend on its result.

## 1.12.1

The main button of a dialog also keeps its place when a scrollbar appears. No token changes.

- Dialog 1.0.5: its main button does not move when a scrollbar appears.

## 1.12.0

A link opens, and copying it comes second. No token changes.

- Address 1.0.0: an address that opens in the browser, in a line or in large with its button.
- Button 1.2.0: a large variant, for the main button that opens what was just started.

## 1.11.1

The main button of a dialog or of guided steps has one place: at the bottom right, always in sight. No token changes.

- Dialog 1.0.4: its footer stays in sight when the content scrolls, and what goes back is at its left.
- Steps 1.0.6: the buttons of the guided steps are in a bar at the bottom of the window, and the page starts from the top.

## 1.11.0

The main colour can be chosen among seven. Pink stays the default, and the logo stays pink.

- Six groups of tokens under `main`: violet, blue, cyan, green, yellow and orange. Each replaces `brand`,
  `accent` and `brand-hot`, and the states that would be taken for it: `info` with the blue, `ok` with the
  green, `warn` and `crit` with the yellow and the orange.
  The yellow has a lighter `accent-bg` too, for the texts over it.
- Swatch 1.0.0: the choice of a main colour.

## 1.10.0

The window can be zoomed. No token changes.

- ZoomNote 1.0.0: the new zoom, said for a moment over the screen.

## 1.9.2

The bar of the window stays at the top of a very narrow or short window. No token changes.

- Dialog 1.0.3: it never goes under that bar, whose other buttons it hides.
- HelpPanel 1.0.4: it starts under that bar there too.
- Steps 1.0.5: the guided steps hide the way back when it has a line of its own.

## 1.9.1

The brand guide says what the sidebar work settled: the colours of what waits, the movements and the bar of the window.

- SidebarBar 1.1.2: its rules say how the menu is hidden and comes back.
- NavItem 1.3.1: its rules say when its neon lights.

## 1.9.0

One bar at the top, which is the bar of the window.

- WindowControls 1.0.0: reduce, maximize or restore, and close, at the end of the top bar.
- Steps 1.0.4: the guided steps start under the bar of the window.
- HelpPanel 1.0.3: it leaves the bar of the window whole.
- SidebarBar 1.1.1: its empty room drags the window, as the bar beside it.
- Dialog 1.0.2: it never reaches the bar of the window.

## 1.8.1

The sidebar can be hidden. No token changes.

- SidebarBar 1.1.0: the button that hides the sidebar, or keeps it shown.
- NavItem 1.3.0: hidden, the sidebar slides back over the screen from the left edge, then the neon of the current entry and its picture light up, with that of unread notifications.

## 1.8.0

The head of the sidebar. No token changes.

- SidebarBar 1.0.0: back, forward and refresh, in two lines at the icon width.
- NavItem 1.2.0: a bar with back, forward and refresh heads the sidebar; the search sits under it on one line and lights up like the current entry, without its tube.

## 1.7.0

The sidebar is sized by its edge.

- SplitHandle 1.0.0: the edge of a panel, dragged or moved with the keys.
- NavItem 1.1.0: the sections scroll under the search; the sidebar is as wide as its edge was left, down to a notch at its pictures; no shortcut keys under 216px.

## 1.6.2

A workstation that is not an environment is not a broken one.

- Pill 1.1.1: `StatusBadge` shows `absent`, « Non installé », with the empty circle.

## 1.6.1

The search lists what it finds by category. No token changes.

- CommandPalette 1.1.0: entries are grouped under their `category`, which stays in sight and can be searched.

## 1.6.0

A screen with nothing to show says what is missing and what to do, as the mockup does.

- EmptyState 1.1.0: every empty screen and every filter without a result uses it; it is stable.
- Tabs 1.1.1: an empty state inside a tab keeps the space of a table.

## 1.5.0

Tables, tabs and gauges are Vue components too.

- Table 1.1.0: `DataTable` is every table, with its caption, its columns and its scroll.
- Tabs 1.1.0: `TabGroup` is every group of tabs, `FilterTabs` the choice that narrows a list.
- Card 1.1.1: a table inside follows `DataTable`, drawn as before.
- Meter 1.1.0: `GaugeBar` is the bar alone, that `LoadGauge` and the overview share.

## 1.4.0

What a form is made of is a set of Vue components too.

- Field 1.1.0: `FormField` links a label, a help and an error to its control; `TextInput`, `CheckBox` and `ChoiceCard` are every other control. The error is always written before the help.
- Button 1.1.2: the fields of its question are those of the design system, drawn as before.
- CommandPalette 1.0.1: its field is a `TextInput`, drawn as before.

## 1.3.0

Cards, tiles and banners are Vue components too.

- Card 1.1.0: `BaseCard` is every card, `KpiTile` every figure of the overview.
- Banner 1.1.0: `BaseBanner` is every banner.
- Button 1.1.1: the warning of its question is a `BaseBanner`, drawn as before.
- Steps 1.0.3: its cards are `BaseCard`, drawn as before.

## 1.2.0

Buttons, pills and switches are Vue components that every screen uses, not classes to copy.

- Button 1.1.0: `BaseButton` is every button; the reason of a button that is not available stands apart from it.
- Pill 1.1.0: `StatePill` is every pill.
- Switch 1.0.0: first version.
- Toast 1.0.1: its buttons and its pills are those of the design system, drawn as before.
- Table 1.0.1: its buttons and its pills are those of the design system, drawn as before.
- Steps 1.0.2: its buttons and its pills are those of the design system, drawn as before.
- Dialog 1.0.1: its buttons and its pills are those of the design system, drawn as before.
- HelpPanel 1.0.2: its buttons and its pills are those of the design system, drawn as before.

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
