import type { Details, Report } from '../api';
import { known } from '../text';

/** The mark that holds for a report in a project. A mark on a project also holds for what belongs to it. */
export function covering(d: Details, advisory: string, project: string) {
  const owners = [project, known(project)?.part_of];
  return d.not_relevant?.find((m) => m.advisory === advisory && owners.includes(m.project));
}
/** The projects a report can still be marked for: the one the panel was opened from, or else all that use it. Malware is always relevant. */
export const markable = (d: Details, r: Report, project: string) => (r.malware ? []
  : [...new Set(project ? [project] : d.uses.map((u) => u.project).filter(Boolean))].filter((p) => !covering(d, r.id, p)));
/** The reports that count in the project the panel was opened from. Without one, all of them. */
export const counting = (d: Details, project: string) => (project ? d.reports.filter((r) => r.malware || !covering(d, r.id, project)) : d.reports);
