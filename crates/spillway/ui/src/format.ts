/** A UTC time of the data, in the time zone of the workstation. */
export function dateTime(value: string): string {
  return new Date(value).toLocaleString("fr-FR");
}

/** A length of time in seconds: "58 s", "1 min 08 s", "2 h 05 min". */
export function duration(seconds: number): string {
  const two = (n: number) => String(n).padStart(2, "0");
  if (seconds < 60) return `${seconds} s`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)} min ${two(seconds % 60)} s`;
  return `${Math.floor(seconds / 3600)} h ${two(Math.floor((seconds % 3600) / 60))} min`;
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
