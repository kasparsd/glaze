// The catalog: Psss apps and the plans sold, from PRODUCTS and PLANS in wrangler.jsonc.
import type { AppEnv } from './env.ts';
import { ALL_PRODUCTS, type Plan, type Product } from './token.ts';

export interface ProductInfo {
  name: string;
  /** The app registers <scheme>://license?token=… */
  url_scheme: string;
}

export interface PlanInfo {
  id: Plan;
  name: string;
  /** Stated in the terms and shown in the apps; never enforced. */
  seats: number;
  products: Product[];
  stripe_price: string;
}

export interface Catalog {
  products: Record<Product, ProductInfo>;
  plans: Record<Plan, PlanInfo>;
}

const ID = /^[a-z0-9][a-z0-9-]{0,31}$/;
const cache = new WeakMap<object, Catalog>();

/** The catalog, checked once per isolate. A broken catalog fails loudly instead of selling the wrong thing. */
export function catalog(env: AppEnv): Catalog {
  const cached = cache.get(env.PLANS);
  if (cached) return cached;
  const products = env.PRODUCTS as Record<string, ProductInfo>;
  for (const [id, p] of Object.entries(products)) {
    if (!ID.test(id) || typeof p?.name !== 'string' || !/^[a-z][a-z0-9+.-]*$/.test(p.url_scheme ?? '')) throw new Error(`PRODUCTS.${id} is not valid`);
  }
  const plans: Record<string, PlanInfo> = {};
  for (const [id, raw] of Object.entries(env.PLANS as Record<string, Omit<PlanInfo, 'id'>>)) {
    const ok =
      ID.test(id) &&
      typeof raw?.name === 'string' &&
      Number.isInteger(raw.seats) &&
      raw.seats > 0 &&
      Array.isArray(raw.products) &&
      raw.products.length > 0 &&
      raw.products.every((p) => p === ALL_PRODUCTS || Object.hasOwn(products, p)) &&
      typeof raw.stripe_price === 'string';
    if (!ok) throw new Error(`PLANS.${id} is not valid`);
    plans[id] = { id, ...raw };
  }
  const result = { products, plans };
  cache.set(env.PLANS, result);
  return result;
}

export function planById(env: AppEnv, id: string): PlanInfo | null {
  const { plans } = catalog(env);
  return Object.hasOwn(plans, id) ? (plans[id] ?? null) : null;
}

export function planForStripePrice(env: AppEnv, priceId: string): PlanInfo | null {
  return Object.values(catalog(env).plans).find((p) => p.stripe_price === priceId) ?? null;
}

/** The apps a license covers, as catalog entries ("*" is every app in the catalog today). */
export function productsCovered(env: AppEnv, products: Product[]): (ProductInfo & { id: Product })[] {
  const all = catalog(env).products;
  const ids = products.includes(ALL_PRODUCTS) ? Object.keys(all) : products.filter((p) => Object.hasOwn(all, p));
  return ids.map((id) => ({ id, ...(all[id] as ProductInfo) }));
}

/**
 * The apps a license covers, named the way people know them: "Glaze", "Glaze and Notes", or
 * "every app from Psss". Psss is named only as the maker, never as a product.
 */
export function coverageText(env: AppEnv, products: Product[]): string {
  if (products.includes(ALL_PRODUCTS)) return 'every app from Psss';
  const names = productsCovered(env, products).map((p) => p.name);
  return names.length <= 1 ? (names[0] ?? 'the app') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;
}

/** "Glaze works" / "Glaze and Notes work" / "Every app from Psss works", for the honor-system line. */
export function coverageWorks(env: AppEnv, products: Product[]): string {
  const text = coverageText(env, products);
  const plural = !products.includes(ALL_PRODUCTS) && productsCovered(env, products).length > 1;
  return `${text.charAt(0).toUpperCase()}${text.slice(1)} ${plural ? 'work' : 'works'} fully without a license; yours pays for ${plural || products.includes(ALL_PRODUCTS) ? 'their' : 'its'} development.`;
}

/** The single app name for a subject line, or null when a license covers several. */
export function singleAppName(env: AppEnv, products: Product[]): string | null {
  if (products.includes(ALL_PRODUCTS)) return null;
  const apps = productsCovered(env, products);
  return apps.length === 1 ? apps[0]!.name : null;
}

/**
 * The page that opens a license in its app: /license?apps=<ids>#<token>. The query names the apps
 * the license covers ("*" for every app) so the page shows their buttons without reading the
 * token; the token stays in the fragment, which never reaches the server or its logs.
 */
export function licensePageUrl(env: AppEnv, products: Product[], token: string): string {
  return `${env.PUBLIC_URL}/license?apps=${products.map(encodeURIComponent).join(',')}#${token}`;
}
