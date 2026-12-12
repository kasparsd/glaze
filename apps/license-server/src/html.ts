// Small HTML helpers: escaping, one page layout, responses with a strict CSP.

export function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c] ?? c);
}

export interface Page {
  title: string;
  body: string;
  /** Inline script, allowed through a per-response nonce. */
  script?: string;
  refreshSeconds?: number;
  status?: number;
  /**
   * An extra origin the page's forms may submit to, beyond this site. Browsers apply
   * `form-action` to the redirects a POST ends in too, so the one page whose form redirects
   * to the payment provider's portal names it; every other page stays on 'self'.
   */
  formActionOrigin?: string;
  /** Extra response headers, such as Retry-After. */
  headers?: Record<string, string>;
}

const STYLE = `
:root { color-scheme: light dark; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif; line-height: 1.5; }
body { max-width: 34rem; margin: 3rem auto; padding: 0 1.25rem; }
h1 { font-size: 1.5rem; margin-bottom: .5rem; }
textarea { width: 100%; font: .85rem ui-monospace, SFMono-Regular, Menlo, monospace; padding: .5rem; box-sizing: border-box; }
input[type=email] { width: 100%; font: inherit; padding: .4rem .5rem; box-sizing: border-box; }
.actions { display: flex; gap: .75rem; flex-wrap: wrap; margin: 1rem 0; }
.button, button { font: inherit; padding: .45rem 1rem; border-radius: .5rem; border: 1px solid #8884; background: Canvas; color: CanvasText; text-decoration: none; cursor: pointer; }
.primary { background: #0a64d6; border-color: #0a64d6; color: #fff; }
.muted { opacity: .7; font-size: .9rem; }
`;

export function htmlResponse(page: Page): Response {
  const nonce = crypto.randomUUID().replace(/-/g, '');
  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">${page.refreshSeconds ? `<meta http-equiv="refresh" content="${page.refreshSeconds}">` : ''}
<title>${escapeHtml(page.title)} · Psss</title><style>${STYLE}</style></head>
<body>${page.body}${page.script ? `<script nonce="${nonce}">${page.script}</script>` : ''}</body></html>`;
  return new Response(html, {
    status: page.status ?? 200,
    headers: {
      'content-type': 'text/html; charset=utf-8',
      'cache-control': 'no-store',
      'referrer-policy': 'no-referrer',
      'x-content-type-options': 'nosniff',
      ...page.headers,
      'content-security-policy': `default-src 'none'; style-src 'unsafe-inline'; script-src 'nonce-${nonce}'; form-action 'self'${page.formActionOrigin ? ` ${page.formActionOrigin}` : ''}; frame-ancestors 'none'; base-uri 'none'`,
    },
  });
}

/** <scheme>://license?token=… opens that app's Settings › License with the token filled in. */
export function appLink(scheme: string, token: string): string {
  return `${scheme}://license?token=${encodeURIComponent(token)}`;
}
