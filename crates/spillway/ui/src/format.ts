/** A UTC time of the data, in the time zone of the workstation. */
export function dateTime(value: string): string {
  return new Date(value).toLocaleString("fr-FR");
}
