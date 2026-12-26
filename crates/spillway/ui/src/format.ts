/** A UTC time of the data, in the time zone of the workstation. */
export function dateTime(value: string): string {
  return new Date(value).toLocaleString("fr-FR");
}

/** A short time for a list: the time today, "hier" and the time, else the day and the time. */
export function shortTime(value: string, now: Date = new Date()): string {
  const date = new Date(value);
  const time = date.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
  const day = (d: Date) => d.toDateString();
  if (day(date) === day(now)) return time;
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (day(date) === day(yesterday)) return `hier ${time}`;
  const month = date.toLocaleDateString("fr-FR", {
    day: "2-digit",
    month: "2-digit",
    ...(date.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  });
  return `${month} ${time}`;
}
