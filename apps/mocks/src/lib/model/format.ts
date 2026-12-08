export function bytes(n: number, digits = 1): string {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (n >= 1024 && i < units.length - 1) { n /= 1024; i++; }
  return `${n.toFixed(i === 0 || n >= 100 ? 0 : digits)} ${units[i]}`;
}

export function rate(bps: number): string {
  return `${bytes(bps)}/s`;
}

export function count(n: number): string {
  return n.toLocaleString('en-US');
}

export function ago(d: Date | null, now = new Date()): string {
  if (!d) return 'never';
  const s = Math.round((now.getTime() - d.getTime()) / 1000);
  if (s < 45) return 'just now';
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} hr ago`;
  const days = Math.round(h / 24);
  return days === 1 ? 'yesterday' : `${days} days ago`;
}

export function until(d: Date | null, now = new Date()): string {
  if (!d) return '';
  const m = Math.max(1, Math.round((d.getTime() - now.getTime()) / 60000));
  if (m < 60) return `${m} min`;
  const h = Math.round(m / 60);
  return h < 24 ? `${h} hr` : `${Math.round(h / 24)} days`;
}

export function duration(seconds: number): string {
  if (!isFinite(seconds) || seconds <= 0) return '—';
  const m = Math.round(seconds / 60);
  if (m < 1) return 'less than a minute';
  if (m < 60) return `${m} min`;
  const h = Math.round(m / 60);
  if (h < 36) return `${h} hr`;
  return `${Math.round(h / 24)} days`;
}

export function date(d: Date): string {
  return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: 'numeric' });
}

export function dateTime(d: Date): string {
  return d.toLocaleString('en-US', { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit', hour12: false });
}

export function time(d: Date): string {
  return d.toLocaleTimeString('en-US', { hour: '2-digit', minute: '2-digit', hour12: false });
}

export function pct(done: number, total: number): number {
  return total ? Math.min(100, (done / total) * 100) : 0;
}
