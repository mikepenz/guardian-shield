/** A day such as `2026-12-31`. Noon keeps it the same day in every time zone. */
const at = (day: string) => new Date(`${day}T12:00:00`);
export const dayName = (day: string, today: string, yesterday: string) =>
  day === today ? 'Today' : day === yesterday ? 'Yesterday' : at(day).toLocaleDateString('en-GB', { weekday: 'long' });
export const dayShort = (day: string) => at(day).toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' }).replace(',', '');
