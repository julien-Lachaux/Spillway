# Describe a project for Spillway

Describe the software project of the starting prompt, given with this message, as one JSON object.

- Reply with the JSON object and nothing else: no text around it, no comment in it.
- Use only the fields listed below. Any other field is refused.
- Keep the answer under 65536 bytes.

Facts about one garden.

## Fields

Each field is named by its JSON pointer.

### `/version` (required)

- Value: exactly `2`
- Meaning: Schema version.

### `/plot` (required)

- Value: object
- Meaning: The plot.

### `/plot/name` (required)

- Value: string, at most 10 characters
- Meaning: Its name.
- Examples: `"north"`, `"south"`

### `/plot/size` (optional)

- Value: integer, 1 to 9

### `/colours` (required)

- Value: list, at least 1 items, never the same item twice; each item: one of `"red"`, `"blue"`
- Examples: `["red"]`

### `/beds` (optional)

- Value: object, at most 5 entries
- Each name: string, matching `^[a-z]+$`, not matching `^x`
- Each value: object

### `/beds/<key>/wet` (required when `/beds/<key>` is present)

- Value: `true` or `false`

### `/beds/<key>/tool` (optional)

- Value: `tool` (see Named values); or exactly `"none"`

### `/notes` (optional)

- Value: list, at most 3 items; each item: object
- Default: `[]`

### `/notes/<n>/text` (required when `/notes/<n>` is present)

- Value: string, at least 1 characters

## Named values

### `tool`

- Value: list, at most 4 items; item 1: string, matching `^[a-z]+$`; each other item: string
- Meaning: A tool, then its options.

## Rules between fields

- A wet bed needs a tool.

## Smallest valid answer

```json
{
  "version": 2,
  "plot": {
    "name": "north"
  },
  "colours": [
    "red"
  ]
}
```
