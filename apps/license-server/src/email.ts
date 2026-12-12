// Email through the Cloudflare Email Service binding. A failed send is logged and reported as
// false, never thrown: a license must not be lost because a mail didn't go out (/recover can
// resend it).
import type { AppEnv } from './env.ts';
import { escapeHtml } from './html.ts';
import { type LicenseRow, productsOf } from './licenses.ts';
import { coverageText, coverageWorks, licensePageUrl, planById, productsCovered, singleAppName } from './plans.ts';

export interface Mail {
  to: string;
  subject: string;
  text: string;
  html: string;
}

export async function sendMail(env: AppEnv, mail: Mail): Promise<boolean> {
  try {
    await env.EMAIL.send({
      from: { email: env.MAIL_FROM, name: env.MAIL_FROM_NAME },
      replyTo: env.SUPPORT_EMAIL,
      to: mail.to,
      subject: mail.subject,
      text: mail.text,
      html: mail.html,
    });
    return true;
  } catch (error) {
    console.error('email: send failed', { code: (error as { code?: string }).code, message: (error as Error).message });
    return false;
  }
}

function formatDay(day: string): string {
  return new Date(`${day}T00:00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
}

/** "Family supporter license for Glaze" */
export function licenseTitle(env: AppEnv, license: Pick<LicenseRow, 'plan' | 'products'>): string {
  const plan = planById(env, license.plan)?.name ?? license.plan.charAt(0).toUpperCase() + license.plan.slice(1);
  return `${plan} supporter license for ${coverageText(env, productsOf(license))}`;
}

/** Where to paste: "Glaze › Settings › License", or "the app's Settings › License" for several. */
export function pasteHint(env: AppEnv, license: Pick<LicenseRow, 'products'>): string {
  const apps = productsCovered(env, productsOf(license));
  return `${apps.length === 1 ? `${apps[0]!.name} ›` : 'the app’s'} Settings › License`;
}

/**
 * The license in an email. The primary link is the https license page, whose button opens the
 * app: mail clients (Gmail among them) strip or block custom-scheme links like glaze://, so
 * none is used here. The token itself stays pasteable.
 */
function licenseBlock(env: AppEnv, license: LicenseRow, token: string): { text: string; html: string } {
  const pageLink = licensePageUrl(env, productsOf(license), token);
  const apps = productsCovered(env, productsOf(license));
  const target = apps.length === 1 ? apps[0]!.name : 'your apps';
  const name = license.display_name ? `, in the name of ${license.display_name}` : '';
  return {
    text: `${licenseTitle(env, license)}${name}, paid through ${formatDay(license.paid_through)}.

Add it to ${target}:
${pageLink}

Or paste the license in ${pasteHint(env, license)}:
${token}
`,
    html: `<p><strong>${escapeHtml(licenseTitle(env, license))}</strong>${escapeHtml(name)}, paid through ${escapeHtml(formatDay(license.paid_through))}.</p>
<p style="margin:20px 0"><a href="${escapeHtml(pageLink)}" style="display:inline-block;padding:10px 20px;border-radius:8px;background:#0a64d6;color:#ffffff;font-weight:600;text-decoration:none">Add to ${escapeHtml(apps.length === 1 ? apps[0]!.name : 'your apps')}</a></p>
<p>Or paste the license in ${escapeHtml(pasteHint(env, license))}:</p>
<pre style="white-space:pre-wrap;word-break:break-all;font-size:12px">${escapeHtml(token)}</pre>`,
  };
}

const FOOTER_TEXT = (env: AppEnv, works: string) => `
${works} Thank you.
Manage or cancel the subscription: ${env.PUBLIC_URL}/manage
Questions: reply to this email.
`;

export function licenseMail(env: AppEnv, license: LicenseRow, token: string, change: 'created' | 'renewed'): Mail {
  const block = licenseBlock(env, license, token);
  const products = productsOf(license);
  const coverage = coverageText(env, products);
  const app = singleAppName(env, products);
  const works = coverageWorks(env, products);
  const intro = change === 'created' ? `Thank you for supporting ${coverage}.` : `Thank you for supporting ${coverage} for another year. Here is your renewed license.`;
  return {
    to: license.email,
    subject: `Your ${app ? `${app} ` : ''}supporter license${change === 'renewed' ? ', renewed' : ''}`,
    text: `${intro}\n\n${block.text}${FOOTER_TEXT(env, works)}`,
    html: `<p>${escapeHtml(intro)}</p>${block.html}<p style="color:#666;font-size:13px">${escapeHtml(works)}<br><a href="${escapeHtml(env.PUBLIC_URL)}/manage">Manage or cancel the subscription</a> · Questions: reply to this email.</p>`,
  };
}

export function recoverMail(env: AppEnv, email: string, licenses: { license: LicenseRow; token: string }[]): Mail {
  const blocks = licenses.map(({ license, token }) => licenseBlock(env, license, token));
  return {
    to: email,
    subject: 'Your supporter licenses',
    text: `Here ${licenses.length === 1 ? 'is the license' : 'are the licenses'} bought with this email address.\n\n${blocks.map((b) => b.text).join('\n---\n\n')}${FOOTER_TEXT(env, 'The apps work fully without a license; yours pays for their development.')}`,
    html: `<p>Here ${licenses.length === 1 ? 'is the license' : 'are the licenses'} bought with this email address.</p>${blocks.map((b) => b.html).join('<hr>')}`,
  };
}

/**
 * Billing links for an address, one per billing account. With several, each says which licenses
 * it manages, so the person can tell them apart.
 */
export function manageMail(env: AppEnv, email: string, accounts: { licenses: LicenseRow[]; link: string }[]): Mail {
  const describe = (licenses: LicenseRow[]) =>
    licenses.map((l) => `${licenseTitle(env, l)}, paid through ${formatDay(l.paid_through)}`).join('; ');
  const ignore = "If you didn't ask for this, ignore this email.";
  if (accounts.length === 1) {
    const { licenses, link } = accounts[0]!;
    return {
      to: email,
      subject: 'Manage your supporter subscription',
      text: `Open this link within 30 minutes to manage or cancel your supporter subscription (${describe(licenses)}):\n${link}\n\n${ignore}\n`,
      html: `<p><a href="${escapeHtml(link)}">Manage or cancel your supporter subscription</a> (the link works once, for 30 minutes).</p><p>${escapeHtml(describe(licenses))}.</p><p style="color:#666;font-size:13px">${escapeHtml(ignore)}</p>`,
    };
  }
  return {
    to: email,
    subject: 'Manage your supporter subscriptions',
    text: `This address has ${accounts.length} supporter subscriptions. Each link opens one of them, works once, for 30 minutes:\n\n${accounts
      .map(({ licenses, link }) => `${describe(licenses)}\n${link}`)
      .join('\n\n')}\n\n${ignore}\n`,
    html: `<p>This address has ${accounts.length} supporter subscriptions. Each link opens one of them, and works once, for 30 minutes.</p><ul>${accounts
      .map(({ licenses, link }) => `<li><a href="${escapeHtml(link)}">${escapeHtml(describe(licenses))}</a></li>`)
      .join('')}</ul><p style="color:#666;font-size:13px">${escapeHtml(ignore)}</p>`,
  };
}

/**
 * At most `perHour` request-triggered emails to one address; old rows are pruned as we go. Call it
 * only once an email is really going out: an address with no license leaves no row.
 */
export async function allowRequestMail(env: AppEnv, email: string, kind: 'recover' | 'manage', perHour = 3): Promise<boolean> {
  const hourAgo = new Date(Date.now() - 3_600_000).toISOString();
  await env.DB.prepare('DELETE FROM mail_log WHERE sent_at < ?').bind(new Date(Date.now() - 86_400_000).toISOString()).run();
  const row = await env.DB.prepare('SELECT COUNT(*) AS n FROM mail_log WHERE email = ? AND sent_at >= ?').bind(email, hourAgo).first<{ n: number }>();
  if ((row?.n ?? 0) >= perHour) return false;
  await env.DB.prepare('INSERT INTO mail_log (email, kind, sent_at) VALUES (?, ?, ?)').bind(email, kind, new Date().toISOString()).run();
  return true;
}
